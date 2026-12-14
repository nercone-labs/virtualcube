//! The API server: a thread per connection, a thread per request, and events and screens
//! pushed to the clients that asked for them.

use base64::Engine as _;
use parking_lot::Mutex;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vcube_api::protocol::*;
use vcube_engine::engine::Engine;
use vcube_engine::runtime::{Display, Machine};

/// The longest line a client may send: a whole configuration fits many times over.
const MAX_LINE: usize = 4 << 20;

/// What every connection shares.
pub struct Server {
    pub engine: Arc<Engine>,
    pub socket: PathBuf,
    /// Open connections, for the idle exit.
    pub connections: AtomicUsize,
    pub last_activity: Mutex<Instant>,
    /// Set by `engine.shutdown`: the main thread exits.
    pub exit: crossbeam_channel::Sender<()>,
}

/// One connection's writer, shared by the threads answering on it.
#[derive(Clone)]
struct Writer(Arc<Mutex<UnixStream>>);

impl Writer {
    fn send(&self, message: &ServerMessage) -> std::io::Result<()> {
        let mut line = serde_json::to_vec(message).map_err(std::io::Error::other)?;
        line.push(b'\n');
        self.0.lock().write_all(&line)
    }

    fn answer(&self, id: u64, result: Result<Value, ApiError>) {
        let r = match result {
            Ok(v) => Response { id, result: Some(v), error: None },
            Err(e) => Response { id, result: None, error: Some(e) },
        };
        let _ = self.send(&ServerMessage::Response(r));
    }
}

/// A screen this connection shows.
#[derive(Clone)]
struct Attached {
    machine: Arc<Machine>,
    display: Arc<Display>,
}

fn bad(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::BadRequest, message)
}

fn params<T: DeserializeOwned>(v: &Value) -> Result<T, ApiError> {
    let v = if v.is_null() { json!({}) } else { v.clone() };
    serde_json::from_value(v).map_err(|e| bad(format!("bad parameters: {e}")))
}

fn to_value<T: serde::Serialize>(v: T) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Hello {
    #[serde(default)]
    client: String,
}

pub fn serve(server: Arc<Server>, listener: UnixListener) {
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                log::warn!("accept: {e}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        // Only this user may talk to the engine; the socket's directory is private, and
        // this checks the peer too (a socket handed over by systemd, a lax umask).
        if !same_user(&stream) {
            log::warn!("refused a connection from another user");
            continue;
        }
        let server = server.clone();
        let _ = std::thread::Builder::new().name("client".into()).spawn(move || {
            server.connections.fetch_add(1, Ordering::SeqCst);
            connection(&server, stream);
            server.connections.fetch_sub(1, Ordering::SeqCst);
            *server.last_activity.lock() = Instant::now();
        });
    }
}

fn same_user(stream: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: getsockopt fills `cred`, whose size is passed.
    let r = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut len) };
    // SAFETY: getuid cannot fail.
    r == 0 && (cred.uid == unsafe { libc::getuid() } || cred.uid == 0)
}

fn connection(server: &Arc<Server>, stream: UnixStream) {
    let Ok(read) = stream.try_clone() else { return };
    let writer = Writer(Arc::new(Mutex::new(stream)));
    let attached: Arc<Mutex<Option<Attached>>> = Arc::new(Mutex::new(None));
    let mut reader = BufReader::new(read);
    let mut line = Vec::new();
    let mut client = String::from("client");
    loop {
        line.clear();
        match std::io::Read::take(&mut reader, MAX_LINE as u64 + 1).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line.len() > MAX_LINE => {
                log::warn!("{client}: a request longer than {MAX_LINE} bytes; closing");
                break;
            }
            Ok(_) => {}
        }
        *server.last_activity.lock() = Instant::now();
        let request: Request = match serde_json::from_slice(&line) {
            Ok(r) => r,
            Err(e) => {
                if !line.iter().all(u8::is_ascii_whitespace) {
                    log::debug!("{client}: unreadable request: {e}");
                }
                continue;
            }
        };
        let Some(id) = request.id else {
            // Notifications: input, in order, at once.
            input(&attached, &request);
            continue;
        };
        if request.method == method::HELLO
            && let Ok(h) = params::<Hello>(&request.params)
            && !h.client.is_empty()
        {
            client = h.client.chars().take(64).collect();
            log::debug!("{client} connected");
        }
        let server = server.clone();
        let writer = writer.clone();
        let attached = attached.clone();
        let _ = std::thread::Builder::new().name("request".into()).spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(&server, &writer, &attached, &request)));
            let result =
                result.unwrap_or_else(|_| Err(ApiError::new(ErrorCode::Internal, format!("{} failed unexpectedly (see the engine's log)", request.method))));
            writer.answer(id, result);
        });
    }
}

fn input(attached: &Mutex<Option<Attached>>, request: &Request) {
    let Some(a) = attached.lock().clone() else { return };
    let p = &request.params;
    let u = |k: &str| p.get(k).and_then(Value::as_u64).unwrap_or(0);
    let i = |k: &str| p.get(k).and_then(Value::as_i64).unwrap_or(0);
    match request.method.as_str() {
        method::INPUT_KEY => {
            let down = p.get("down").and_then(Value::as_bool).unwrap_or(false);
            a.machine.key(u("evdev").min(0x2ff) as u16, u("keysym") as u32, down);
        }
        method::INPUT_POINTER => {
            let (w, h) = a.display.size();
            a.machine.pointer((u("x") as u32).min(w.saturating_sub(1)), (u("y") as u32).min(h.saturating_sub(1)), u("buttons") as u8);
        }
        method::INPUT_SCROLL => {
            a.machine.scroll(u("x") as u32, u("y") as u32, i("dx").clamp(-100, 100) as i32, i("dy").clamp(-100, 100) as i32);
        }
        _ => {}
    }
}

fn frame(f: vcube_engine::runtime::display::FrameInfo) -> Frame {
    Frame { seq: f.seq, width: f.width, height: f.height, shm: f.shm.unwrap_or_default(), damage: f.damage, agent: f.agent, ready: f.ready, closed: f.closed }
}

fn dispatch(server: &Arc<Server>, writer: &Writer, attached: &Arc<Mutex<Option<Attached>>>, r: &Request) -> Result<Value, ApiError> {
    let e = &server.engine;
    let p = &r.params;
    match r.method.as_str() {
        method::HELLO => to_value(e.info(&server.socket)),
        method::SHUTDOWN => {
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct P {
                stop_machines: bool,
            }
            let p: P = params(p)?;
            let running = e.running_count();
            if running > 0 && !p.stop_machines {
                return Err(ApiError::new(ErrorCode::State, format!("{running} machine(s) are running: shut them down first, or stop them with the engine")));
            }
            let _ = server.exit.send(());
            Ok(Value::Bool(true))
        }
        method::SUBSCRIBE => {
            let events = e.subscribe();
            let writer = writer.clone();
            let _ = std::thread::Builder::new().name("events".into()).spawn(move || {
                for event in events {
                    if writer.send(&ServerMessage::Event { event: Box::new(event) }).is_err() {
                        break;
                    }
                }
            });
            Ok(Value::Bool(true))
        }

        method::VM_LIST => to_value(e.list()),
        method::VM_GET => to_value(e.get(&params::<Id>(p)?.id)?),
        method::VM_CREATE => to_value(e.create(params::<CreateParams>(p)?)?),
        method::VM_UPDATE => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                config: vcube_api::VmConfig,
            }
            let p: P = params(p)?;
            to_value(e.update(&p.id, p.config)?)
        }
        method::VM_DELETE => to_value(e.delete(&params::<Id>(p)?.id)?),
        method::VM_CLONE => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                #[serde(default)]
                name: Option<String>,
                #[serde(default)]
                linked: bool,
            }
            let p: P = params(p)?;
            to_value(e.clone_machine(&p.id, p.name, p.linked)?)
        }
        method::VM_IMPORT => {
            #[derive(Deserialize)]
            struct P {
                path: PathBuf,
            }
            to_value(e.import(&params::<P>(p)?.path)?)
        }
        method::VM_START => to_value(e.start(&params::<Id>(p)?.id)?),
        method::VM_STOP => to_value(e.stop(&params::<StopParams>(p)?)?),
        method::VM_REBOOT => to_value(e.reboot(&params::<Id>(p)?.id)?),
        method::VM_RESET => to_value(e.reset(&params::<Id>(p)?.id)?),
        method::VM_PAUSE => to_value(e.pause(&params::<Id>(p)?.id)?),
        method::VM_RESUME => to_value(e.resume(&params::<Id>(p)?.id)?),
        method::VM_KEYS => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                #[serde(default)]
                keys: Vec<u16>,
                #[serde(default)]
                combo: Option<String>,
            }
            let p: P = params(p)?;
            let keys = match p.combo {
                Some(c) => vcube_api::keys::parse_combo(&c).map_err(|m| ApiError::new(ErrorCode::Invalid, m))?,
                None => p.keys,
            };
            to_value(e.keys(&p.id, &keys)?)
        }
        method::VM_TYPE => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                text: String,
            }
            let p: P = params(p)?;
            to_value(e.type_text(&p.id, &p.text)?)
        }
        method::VM_SCREENSHOT => {
            let (width, height, png) = e.screenshot(&params::<Id>(p)?.id)?;
            Ok(json!({"width": width, "height": height, "png": base64::engine::general_purpose::STANDARD.encode(png)}))
        }
        method::VM_CLIPBOARD => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                text: String,
            }
            let p: P = params(p)?;
            to_value(e.set_clipboard(&p.id, &p.text)?)
        }
        method::VM_RESIZE_DISPLAY => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                width: u32,
                height: u32,
                #[serde(default)]
                scale_permille: u32,
            }
            let p: P = params(p)?;
            to_value(e.resize_display(&p.id, p.width, p.height, if p.scale_permille == 0 { 1000 } else { p.scale_permille })?)
        }
        method::VM_USB_ATTACH | method::VM_USB_DETACH => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                device: String,
            }
            let p: P = params(p)?;
            if r.method == method::VM_USB_ATTACH { to_value(e.usb_attach(&p.id, &p.device)?) } else { to_value(e.usb_detach(&p.id, &p.device)?) }
        }
        method::VM_MEDIA => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                #[serde(default)]
                index: usize,
                #[serde(default)]
                path: Option<PathBuf>,
            }
            let p: P = params(p)?;
            to_value(e.media(&p.id, p.index, p.path)?)
        }
        method::VM_DISK_ADD => to_value(e.disk_add(&params::<DiskAddParams>(p)?)?),
        method::VM_DISK_RESIZE => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                index: usize,
                size_gib: u64,
            }
            let p: P = params(p)?;
            to_value(e.disk_resize(&p.id, p.index, p.size_gib)?)
        }
        method::VM_DISK_REMOVE => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                index: usize,
                #[serde(default)]
                delete_file: bool,
            }
            let p: P = params(p)?;
            to_value(e.disk_remove(&p.id, p.index, p.delete_file)?)
        }
        method::VM_SNAPSHOT_LIST => to_value(e.snapshots(&params::<Id>(p)?.id)?),
        method::VM_SNAPSHOT_CREATE | method::VM_SNAPSHOT_REVERT | method::VM_SNAPSHOT_DELETE => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                name: String,
            }
            let p: P = params(p)?;
            match r.method.as_str() {
                method::VM_SNAPSHOT_CREATE => to_value(e.snapshot_create(&p.id, &p.name)?),
                method::VM_SNAPSHOT_REVERT => to_value(e.snapshot_revert(&p.id, &p.name)?),
                _ => to_value(e.snapshot_delete(&p.id, &p.name)?),
            }
        }
        method::VM_LOG => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                #[serde(default)]
                lines: Option<usize>,
            }
            let p: P = params(p)?;
            to_value(e.log(&p.id, p.lines.unwrap_or(200))?)
        }
        method::VM_COMMAND_LINE => {
            let (args, notices) = e.command_line(&params::<Id>(p)?.id)?;
            Ok(json!({"args": args, "notices": notices}))
        }
        method::VM_HEADSET => {
            #[derive(Deserialize)]
            struct P {
                id: String,
                show: bool,
            }
            let p: P = params(p)?;
            to_value(e.headset(&p.id, p.show)?)
        }

        method::HOST_INFO => {
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct P {
                refresh: bool,
            }
            to_value(e.host_report(params::<P>(p)?.refresh))
        }
        method::HOST_DEVICES => to_value(e.host_devices()),
        method::HOST_FIX => {
            #[derive(Deserialize)]
            struct P {
                ids: Vec<String>,
            }
            to_value(e.host_fix(&params::<P>(p)?.ids)?)
        }

        method::DISPLAY_OPEN => {
            let (_, machine, display) = e.display(&params::<Id>(p)?.id)?;
            let f = display.frame_since(0);
            *attached.lock() = Some(Attached { machine, display });
            to_value(frame(f))
        }
        method::DISPLAY_WAIT => {
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct P {
                after: u64,
                timeout_ms: Option<u64>,
            }
            let p: P = params(p)?;
            let a = attached.lock().clone().ok_or_else(|| ApiError::new(ErrorCode::State, "no display is open on this connection: call display.open"))?;
            let timeout = Duration::from_millis(p.timeout_ms.unwrap_or(1000).clamp(1, 10_000));
            to_value(frame(a.display.wait_frame(p.after, timeout)))
        }
        other => Err(bad(format!("no method is called {other:?}"))),
    }
}

/// Binds the socket at `path`, private to the user. A stale socket file (of an engine that
/// crashed) is replaced; the engine's lock says no other engine uses it.
pub fn bind(path: &Path) -> std::io::Result<UnixListener> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = path.parent() {
        use std::os::unix::fs::DirBuilderExt;
        let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
    }
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// The socket systemd passed (socket activation), when it did.
pub fn from_systemd() -> Option<UnixListener> {
    use std::os::fd::FromRawFd;
    let pid: u32 = std::env::var("LISTEN_PID").ok()?.parse().ok()?;
    let fds: u32 = std::env::var("LISTEN_FDS").ok()?.parse().ok()?;
    if pid != std::process::id() || fds < 1 {
        return None;
    }
    // SAFETY: systemd passes the listening socket as descriptor 3 and nothing else owns it.
    let listener = unsafe { UnixListener::from_raw_fd(3) };
    // SAFETY: descriptor 3 is the socket; it must not leak into QEMU.
    unsafe { libc::fcntl(3, libc::F_SETFD, libc::FD_CLOEXEC) };
    // SAFETY: these only clear the environment of this process before threads read it.
    unsafe {
        std::env::remove_var("LISTEN_PID");
        std::env::remove_var("LISTEN_FDS");
        std::env::remove_var("LISTEN_FDNAMES");
    }
    Some(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters() {
        let id: Id = params(&json!({"id": "x"})).unwrap();
        assert_eq!(id.id, "x");
        assert_eq!(params::<Id>(&Value::Null).unwrap_err().code, ErrorCode::BadRequest);
    }
}
