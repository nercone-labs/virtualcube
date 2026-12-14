//! The agent's service: owns the CUBE device, answers the host, and relays what belongs to
//! the user's desktop to the session helper.

use crate::link::Link;
use crate::os;
use cube_protocol::message::{PowerAction, Role};
use cube_protocol::{DecodeError, Message, PROTOCOL_VERSION, features};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

pub const SOFTWARE: &str = concat!("cube-agent ", env!("CARGO_PKG_VERSION"));

/// What the service wants from its platform: sessions to relay to.
pub trait Sessions {
    /// Sends a message to the session helpers; false when none is connected.
    fn send(&mut self, msg: &Message<'_>) -> bool;
    /// Messages the session helpers sent since the last call.
    fn drain(&mut self) -> Vec<Vec<u8>>;
}

/// Lets a kind of log line through a few times a minute, so a peer that keeps sending
/// something wrong does not flood the log.
pub struct Throttle {
    window: Instant,
    count: u32,
    suppressed: u32,
}

impl Throttle {
    const PER_MINUTE: u32 = 5;

    pub fn new() -> Self {
        Self { window: Instant::now(), count: 0, suppressed: 0 }
    }

    /// Whether to log now; when a new minute starts, says how many lines were left out.
    pub fn allow(&mut self) -> bool {
        if self.window.elapsed() >= Duration::from_secs(60) {
            if self.suppressed > 0 {
                log::warn!("({} similar messages suppressed)", self.suppressed);
            }
            *self = Self::new();
        }
        self.count += 1;
        if self.count <= Self::PER_MINUTE {
            true
        } else {
            self.suppressed += 1;
            false
        }
    }
}

/// Runs until `stop` is set. Reopens the device when it resets or the link breaks, waiting
/// longer between attempts while it keeps failing.
pub fn run(stop: &AtomicBool, sessions: &mut dyn Sessions) {
    let started = Instant::now();
    let mut delay = Duration::from_secs(1);
    let mut last_error = String::new();
    while !stop.load(Ordering::SeqCst) {
        let link = match os::open_transport().and_then(|t| Link::open(t, os::FEATURES)) {
            Ok(link) => link,
            Err(e) => {
                // Said once at warning level, then quietly: the device may simply not be there.
                let text = e.to_string();
                if text != last_error {
                    log::warn!("CUBE device: {text}; retrying");
                    last_error = text;
                } else {
                    log::debug!("CUBE device: {text}; retrying");
                }
                sleep_unless_stopped(stop, delay);
                delay = (delay * 2).min(Duration::from_secs(30));
                continue;
            }
        };
        last_error.clear();
        delay = Duration::from_secs(1);
        log::info!("CUBE device up: features {:#x}, {} surface slots", link.features, link.header.layout.slot_count);
        if let Err(e) = serve(link, stop, sessions, started) {
            log::warn!("CUBE link: {e}; reopening");
            sleep_unless_stopped(stop, Duration::from_secs(1));
        }
    }
}

fn sleep_unless_stopped(stop: &AtomicBool, total: Duration) {
    let end = Instant::now() + total;
    while !stop.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100).min(end.saturating_duration_since(Instant::now())));
    }
}

/// Sends a message whose loss the link survives: one too large for the ring, or one the host
/// had no room for, is dropped with a (throttled) warning. A broken ring is still an error.
fn send_lossy(link: &mut Link, msg: &Message<'_>, throttle: &mut Throttle) -> io::Result<()> {
    match link.send(msg) {
        Err(e) if matches!(e.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::TimedOut) => {
            if throttle.allow() {
                log::warn!("message to the host dropped: {e}");
            }
            Ok(())
        }
        other => other,
    }
}

/// The earliest time the host may set: a host clock before this is wrong, not the guest's.
const EARLIEST_TIME_SECS: i64 = 1_704_067_200; // 2024-01-01
/// The latest: also wrong, and past what every clock API takes.
const LATEST_TIME_SECS: i64 = 7_258_118_400; // 2200-01-01
/// Differences up to this are slewed (where the platform can), larger ones stepped.
const SLEW_LIMIT_NANOS: i64 = 1_000_000_000;
/// Differences below this are left alone.
const IGNORE_NANOS: i64 = 10_000_000;

/// Brings the guest's clock to the host's: small differences are slewed so time does not
/// jump, large ones stepped; times no clock should have are refused.
fn sync_time(unix_nanos: i64) {
    let secs = unix_nanos.div_euclid(1_000_000_000);
    if !(EARLIEST_TIME_SECS..LATEST_TIME_SECS).contains(&secs) {
        log::warn!("the host's clock says {secs} s since 1970, which cannot be right; not setting the clock");
        return;
    }
    let Ok(now) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) else {
        // Before 1970: anything the host says is better.
        if let Err(e) = os::set_time(unix_nanos) {
            log::warn!("cannot set the clock: {e}");
        }
        return;
    };
    let now = i64::try_from(now.as_nanos()).unwrap_or(i64::MAX);
    let diff = unix_nanos.saturating_sub(now);
    if diff.unsigned_abs() < IGNORE_NANOS as u64 {
        return;
    }
    if diff.unsigned_abs() <= SLEW_LIMIT_NANOS as u64 {
        match os::slew_time(diff) {
            Ok(()) => {
                log::info!("slewing the clock by {} ms", diff / 1_000_000);
                return;
            }
            Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                // Less than a second off, and nothing to slew with: not worth a jump.
                return;
            }
            Err(e) => log::debug!("cannot slew the clock ({e}); stepping it"),
        }
    }
    log::info!("setting the clock: {} ms {}", diff.unsigned_abs() / 1_000_000, if diff > 0 { "forward" } else { "back" });
    if let Err(e) = os::set_time(unix_nanos) {
        log::warn!("cannot set the clock: {e}");
    }
}

/// The codes of the [`Message::Error`]s the service sends.
mod error_code {
    /// The host asked for something only a user session can do, and there is none.
    pub const NO_SESSION: u32 = 1;
    /// The host's camera stream could not be started.
    pub const CAMERA: u32 = 2;
    /// A power action failed.
    pub const POWER: u32 = 3;
}

/// How long the service waits for the host at a time while the session helpers are quiet.
/// Their messages wait in the inbox meanwhile.
const IDLE_WAIT: Duration = Duration::from_millis(100);
/// How long it waits while a helper is sending (a screen capture sends a frame every few
/// milliseconds), so their messages are not held back by a quiet host.
const BUSY_WAIT: Duration = Duration::from_millis(4);
/// How long a helper counts as sending after its last message.
const BUSY_FOR: Duration = Duration::from_secs(1);

/// One link's worth of the service: the device, and what it keeps between messages.
struct Server<'a> {
    link: Link,
    sessions: &'a mut dyn Sessions,
    camera: Option<os::CameraSink>,
    /// A screen size the host asked for before a user session (which sets it) was there:
    /// handed over once one is (the agent starts before anyone logs in).
    pending_resize: Option<(u32, u32, u32)>,
    dropped: Throttle,
    bad_host: Throttle,
    bad_session: Throttle,
}

fn serve(link: Link, stop: &AtomicBool, sessions: &mut dyn Sessions, started: Instant) -> io::Result<()> {
    let mut server =
        Server { link, sessions, camera: None, pending_resize: None, dropped: Throttle::new(), bad_host: Throttle::new(), bad_session: Throttle::new() };
    server.link.send(&Message::Hello { version: PROTOCOL_VERSION, role: Role::GuestService, features: server.link.features, software: SOFTWARE })?;
    server.send_info()?;
    let mut seq = 0u64;
    let mut last_beat: Option<Instant> = None;
    let mut last_from_session: Option<Instant> = None;

    while !stop.load(Ordering::SeqCst) {
        if last_beat.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            server.link.check()?;
            seq += 1;
            let uptime_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            server.send_lossy(&Message::Heartbeat { seq, uptime_ms })?;
            last_beat = Some(Instant::now());
        }
        if let Some((width, height, scale_permille)) = server.pending_resize
            && server.sessions.send(&Message::DisplayResize { width, height, scale_permille })
        {
            server.pending_resize = None;
        }
        if server.relay_from_sessions()? {
            last_from_session = Some(Instant::now());
        }
        let wait = if last_from_session.is_some_and(|t| t.elapsed() < BUSY_FOR) { BUSY_WAIT } else { IDLE_WAIT };
        let Some(bytes) = server.link.recv(wait)? else { continue };
        let bytes = bytes.to_vec();
        server.handle_host(&bytes)?;
    }
    server.link.close();
    Ok(())
}

impl Server<'_> {
    fn send_lossy(&mut self, msg: &Message<'_>) -> io::Result<()> {
        send_lossy(&mut self.link, msg, &mut self.dropped)
    }

    fn send_error(&mut self, code: u32, text: &str) -> io::Result<()> {
        self.send_lossy(&Message::Error { code, text })
    }

    fn send_info(&mut self) -> io::Result<()> {
        let info = os::guest_info();
        let msg = Message::GuestInfo { os: info.os, os_name: &info.os_name, kernel: &info.kernel, hostname: &info.hostname, addresses: &info.addresses };
        self.send_lossy(&msg)?;
        if self.link.features & features::GPU_INFO != 0 {
            let gpu = os::gpu_info();
            self.send_lossy(&Message::GpuInfo { apis: gpu.apis, renderer: &gpu.renderer, driver: &gpu.driver })?;
        }
        Ok(())
    }

    /// Passes what the session helpers sent on to the host, as far as they may send it.
    /// Returns whether there was anything.
    fn relay_from_sessions(&mut self) -> io::Result<bool> {
        let frames = self.sessions.drain();
        for frame in &frames {
            match Message::decode(frame) {
                Ok(msg) if crate::ipc::from_session(&msg) => self.send_lossy(&msg)?,
                Ok(msg) => {
                    if self.bad_session.allow() {
                        log::warn!("a session helper may not send {msg:?}; dropped");
                    }
                }
                Err(e) => {
                    if self.bad_session.allow() {
                        log::warn!("bad message from a session helper: {e}");
                    }
                }
            }
        }
        Ok(!frames.is_empty())
    }

    /// Handles one message from the host.
    fn handle_host(&mut self, bytes: &[u8]) -> io::Result<()> {
        let msg = match Message::decode(bytes) {
            Ok(m) => m,
            // From a newer host: skipped.
            Err(DecodeError::UnknownKind(_)) => return Ok(()),
            Err(e) => {
                if self.bad_host.allow() {
                    log::warn!("bad message from the host: {e}");
                }
                return Ok(());
            }
        };
        if crate::ipc::for_session(&msg) {
            return self.hand_to_session(msg);
        }
        match msg {
            Message::Hello { software, .. } => log::info!("host: {software}"),
            Message::SetTime { unix_nanos } if self.link.features & features::TIME_SYNC != 0 => sync_time(unix_nanos),
            Message::Power { action } => {
                log::info!("the host asks to {action:?}");
                if let Err(e) = os::power(action) {
                    self.send_error(error_code::POWER, &format!("power: {e}"))?;
                }
            }
            Message::QueryInfo => self.send_info()?,
            Message::NetTune { mac, queues } => {
                if let Err(e) = os::net_tune(mac, queues) {
                    log::info!("network tuning: {e}");
                }
            }
            Message::CameraStart { width, height, fourcc, fps } => {
                // The old stream (if any) ends first: it may hold the device the new one opens.
                self.camera = None;
                match os::CameraSink::start(width, height, fourcc, fps) {
                    Ok(c) => self.camera = Some(c),
                    Err(e) => self.send_error(error_code::CAMERA, &format!("camera: {e}"))?,
                }
            }
            Message::CameraFrame { slot, len, .. } => {
                self.camera_frame(slot, len);
                self.send_lossy(&Message::SurfaceRelease { slot })?;
            }
            Message::CameraStop => self.camera = None,
            _ => {}
        }
        Ok(())
    }

    /// Hands a message to the session helpers, or does what can be done without one.
    fn hand_to_session(&mut self, msg: Message<'_>) -> io::Result<()> {
        if self.sessions.send(&msg) {
            return Ok(());
        }
        match msg {
            Message::DisplayResize { width, height, scale_permille } => self.pending_resize = Some((width, height, scale_permille)),
            Message::CaptureStart { .. } => self.send_error(error_code::NO_SESSION, "no user session to capture")?,
            // No session to lock: lock what there is.
            Message::Power { action: PowerAction::LockScreen } => {
                if let Err(e) = os::power(PowerAction::LockScreen) {
                    log::info!("lock: {e}");
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Feeds the camera the frame the host put in `slot`.
    fn camera_frame(&mut self, slot: u32, len: u32) {
        let Some(cam) = self.camera.as_mut() else { return };
        match self.link.read_slot(slot, len as usize) {
            Some(data) => {
                if let Err(e) = cam.frame(&data)
                    && self.bad_host.allow()
                {
                    log::warn!("camera: {e}");
                }
            }
            None => {
                if self.bad_host.allow() {
                    log::warn!("camera frame of {len} bytes in slot {slot} lies outside the slots");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_lets_a_few_through() {
        let mut t = Throttle::new();
        let allowed = (0..100).filter(|_| t.allow()).count();
        assert_eq!(allowed, Throttle::PER_MINUTE as usize);
    }
}
