//! A blocking client of the engine, for the command line and tests.
//!
//! [`Client::connect`] starts the engine when it is not running: it is `vcubed`, found beside
//! this program, in `../libexec/virtualcube`, or on `PATH`.

use crate::protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("cannot reach the VirtualCUBE engine at {path}: {source}")]
    Connect { path: PathBuf, source: std::io::Error },
    #[error("the VirtualCUBE engine could not be started: {0}")]
    Spawn(String),
    #[error("the connection to the engine failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("the engine answered something unexpected: {0}")]
    Protocol(String),
    #[error("{0}")]
    Api(#[from] ApiError),
}

impl ClientError {
    /// The API's error code, for an error the engine sent.
    pub fn code(&self) -> Option<ErrorCode> {
        match self {
            Self::Api(e) => Some(e.code),
            _ => None,
        }
    }
}

/// What `engine.hello` answers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EngineInfo {
    pub version: String,
    pub protocol: u32,
    pub pid: u32,
    pub socket: PathBuf,
    pub machines_dir: PathBuf,
    /// Machines running now.
    pub running: u32,
    /// Seconds since the Unix epoch.
    pub started_at: u64,
}

pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    next_id: u64,
    events: VecDeque<Event>,
    info: Option<EngineInfo>,
}

/// Finds `vcubed`.
pub fn engine_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VCUBED").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok();
    let dir = exe.as_deref().and_then(Path::parent);
    let near = dir.into_iter().flat_map(|d| [d.join("vcubed"), d.join("../libexec/virtualcube/vcubed")]);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = std::env::split_paths(&path).map(|d| d.join("vcubed"));
    near.chain(on_path).chain(["/usr/libexec/virtualcube/vcubed".into(), "/usr/local/libexec/virtualcube/vcubed".into()]).find(|p| p.is_file())
}

/// Starts the engine in the background, in its own session, to exit when idle.
fn spawn_engine() -> Result<(), ClientError> {
    use std::os::unix::process::CommandExt;
    let bin = engine_binary().ok_or_else(|| ClientError::Spawn("vcubed was not found: is VirtualCUBE installed?".into()))?;
    let mut cmd = std::process::Command::new(&bin);
    cmd.arg("--idle-exit").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // SAFETY: setsid is async-signal-safe; the engine leaves this program's session, so it
    // outlives a terminal that closes.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| ClientError::Spawn(format!("{}: {e}", bin.display())))?;
    // The engine forks nothing: it is reaped here when it exits early, else by init later.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

impl Client {
    /// Connects to the user's engine, starting it when it does not run.
    pub fn connect() -> Result<Self, ClientError> {
        Self::connect_with(&crate::paths::socket_path(), true)
    }

    /// Connects to the engine at `socket`; when `spawn` and nothing listens there, starts it
    /// and waits for it.
    pub fn connect_with(socket: &Path, spawn: bool) -> Result<Self, ClientError> {
        let mut client = match Self::open(socket) {
            Ok(c) => c,
            Err(e) if spawn => {
                log_debug(&format!("starting the engine ({e})"));
                spawn_engine()?;
                // A previous engine may still be shutting its machines down.
                Self::wait_for(socket, Duration::from_secs(240))?
            }
            Err(source) => return Err(ClientError::Connect { path: socket.to_owned(), source }),
        };
        let info = client.hello()?;
        // An engine of another version (VirtualCUBE was updated while it ran) is restarted
        // when it runs no machines; else it is used as it is, if it speaks this protocol.
        if spawn && info.version != env!("CARGO_PKG_VERSION") && info.running == 0 {
            let _ = client.call::<Value>(method::SHUTDOWN, serde_json::json!({}));
            drop(client);
            let deadline = Instant::now() + Duration::from_secs(10);
            while Self::open(socket).is_ok() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            spawn_engine()?;
            client = Self::wait_for(socket, Duration::from_secs(20))?;
            client.hello()?;
        } else if info.protocol != PROTOCOL_VERSION {
            return Err(ClientError::Protocol(format!(
                "the running engine (version {}) speaks protocol {}, this program {}: stop its machines and run `vcube engine restart`",
                info.version, info.protocol, PROTOCOL_VERSION
            )));
        }
        Ok(client)
    }

    fn open(socket: &Path) -> std::io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Self { writer: stream, reader, next_id: 1, events: VecDeque::new(), info: None })
    }

    fn wait_for(socket: &Path, timeout: Duration) -> Result<Self, ClientError> {
        let deadline = Instant::now() + timeout;
        loop {
            match Self::open(socket) {
                Ok(c) => return Ok(c),
                Err(e) if Instant::now() >= deadline => return Err(ClientError::Connect { path: socket.to_owned(), source: e }),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    fn hello(&mut self) -> Result<EngineInfo, ClientError> {
        let client = std::env::current_exe().ok().and_then(|e| e.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        let info: EngineInfo = self.call(method::HELLO, serde_json::json!({"client": client, "protocol": PROTOCOL_VERSION}))?;
        self.info = Some(info.clone());
        Ok(info)
    }

    /// What the engine said about itself when this client connected.
    pub fn engine(&self) -> Option<&EngineInfo> {
        self.info.as_ref()
    }

    /// Gives up on answers that take longer than `timeout` (none by default).
    pub fn set_timeout(&mut self, timeout: Option<Duration>) -> std::io::Result<()> {
        self.reader.get_ref().set_read_timeout(timeout)
    }

    fn send(&mut self, request: &Request) -> Result<(), ClientError> {
        let mut line = serde_json::to_vec(request).map_err(|e| ClientError::Protocol(e.to_string()))?;
        line.push(b'\n');
        self.writer.write_all(&line)?;
        Ok(())
    }

    fn read_message(&mut self) -> Result<ServerMessage, ClientError> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(ClientError::Io(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the engine closed the connection")));
        }
        serde_json::from_str(&line).map_err(|e| ClientError::Protocol(format!("{e}: {}", line.trim())))
    }

    /// Calls `method` and waits for its answer; events that arrive meanwhile are kept for
    /// [`Client::next_event`].
    pub fn call<T: DeserializeOwned>(&mut self, method: &str, params: impl Serialize) -> Result<T, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let params = serde_json::to_value(params).map_err(|e| ClientError::Protocol(e.to_string()))?;
        self.send(&Request { id: Some(id), method: method.to_owned(), params })?;
        loop {
            match self.read_message()? {
                ServerMessage::Event { event } => self.events.push_back(*event),
                ServerMessage::Response(r) if r.id == id => {
                    if let Some(e) = r.error {
                        return Err(ClientError::Api(e));
                    }
                    let value = r.result.unwrap_or(Value::Null);
                    return serde_json::from_value(value).map_err(|e| ClientError::Protocol(e.to_string()));
                }
                ServerMessage::Response(_) => {}
            }
        }
    }

    /// Sends a notification, which gets no answer.
    pub fn notify(&mut self, method: &str, params: impl Serialize) -> Result<(), ClientError> {
        let params = serde_json::to_value(params).map_err(|e| ClientError::Protocol(e.to_string()))?;
        self.send(&Request { id: None, method: method.to_owned(), params })
    }

    /// Asks for events.
    pub fn subscribe(&mut self) -> Result<(), ClientError> {
        self.call::<Value>(method::SUBSCRIBE, serde_json::json!({})).map(|_| ())
    }

    /// The next event, waiting for it.
    pub fn next_event(&mut self) -> Result<Event, ClientError> {
        if let Some(e) = self.events.pop_front() {
            return Ok(e);
        }
        loop {
            if let ServerMessage::Event { event } = self.read_message()? {
                return Ok(*event);
            }
        }
    }
}

fn log_debug(text: &str) {
    if std::env::var_os("VCUBE_DEBUG").is_some() {
        eprintln!("vcube: {text}");
    }
}
