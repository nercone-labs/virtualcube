//! The agent's service: owns the CUBE device, answers the host, and relays what belongs to
//! the user's desktop to the session helper.

use crate::link::Link;
use crate::os;
use cube_protocol::message::{PowerAction, Role};
use cube_protocol::{Message, PROTOCOL_VERSION, features};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

pub const SOFTWARE: &str = concat!("cube-agent ", env!("CARGO_PKG_VERSION"));

/// What the service wants from its platform: sessions to relay to.
pub trait Sessions {
    /// Sends a message to the session helpers; false when none is connected.
    fn send(&mut self, msg: &Message<'_>) -> bool;
    /// Messages the session helpers sent since the last call.
    fn drain(&mut self) -> Vec<Vec<u8>>;
}

/// Runs until `stop` is set. Reconnects when the device resets.
pub fn run(stop: Arc<AtomicBool>, sessions: &mut dyn Sessions) {
    let started = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let link = match os::open_transport().and_then(|t| Link::open(t, os::FEATURES)) {
            Ok(link) => link,
            Err(e) => {
                log::warn!("CUBE device: {e}; retrying");
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
        };
        log::info!("CUBE device up: features {:#x}, {} surface slots", link.features, link.header.layout.slot_count);
        if let Err(e) = serve(link, &stop, sessions, started) {
            log::warn!("CUBE link: {e}; reopening");
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

fn serve(mut link: Link, stop: &AtomicBool, sessions: &mut dyn Sessions, started: Instant) -> std::io::Result<()> {
    link.send(&Message::Hello { version: PROTOCOL_VERSION, role: Role::GuestService, features: link.features, software: SOFTWARE })?;
    send_info(&mut link)?;
    let mut camera: Option<os::CameraSink> = None;
    let mut seq = 0u64;
    let mut last_beat = Instant::now() - Duration::from_secs(10);
    let (deferred_tx, deferred_rx) = mpsc::channel::<PowerAction>();
    // A screen size the host asked for before a user session (which sets it) was there:
    // handed over once one is (the agent starts before anyone logs in).
    let mut pending_resize: Option<(u32, u32, u32)> = None;

    while !stop.load(Ordering::SeqCst) {
        if last_beat.elapsed() >= Duration::from_secs(1) {
            seq += 1;
            link.send(&Message::Heartbeat { seq, uptime_ms: started.elapsed().as_millis() as u64 })?;
            last_beat = Instant::now();
            if link.generation_changed() {
                return Err(std::io::Error::other("the host reset the device"));
            }
        }
        if let Some((width, height, scale_permille)) = pending_resize
            && sessions.send(&Message::DisplayResize { width, height, scale_permille })
        {
            pending_resize = None;
        }
        for frame in sessions.drain() {
            match Message::decode(&frame) {
                Ok(msg) => link.send(&msg)?,
                Err(e) => log::warn!("bad message from the session helper: {e}"),
            }
        }

        let Some(bytes) = link.recv(Duration::from_millis(100))? else { continue };
        let bytes = bytes.to_vec();
        let msg = match Message::decode(&bytes) {
            Ok(m) => m,
            Err(cube_protocol::DecodeError::UnknownKind(_)) => continue,
            Err(e) => {
                log::warn!("bad message from the host: {e}");
                continue;
            }
        };
        if crate::ipc::for_session(&msg) {
            if !sessions.send(&msg) {
                if let Message::DisplayResize { width, height, scale_permille } = msg {
                    pending_resize = Some((width, height, scale_permille));
                }
                // Without a session, frames the host sent must still be released.
                if let Message::CaptureStart { .. } = msg {
                    link.send(&Message::Error { code: 1, text: "no user session to capture" })?;
                }
            }
            continue;
        }
        match msg {
            Message::Hello { software, .. } => log::info!("host: {software}"),
            Message::SetTime { unix_nanos } if link.features & features::TIME_SYNC != 0 => {
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as i64).unwrap_or(0);
                // Only correct real drift; small differences are NTP's job.
                if (now - unix_nanos).abs() > 1_000_000_000
                    && let Err(e) = os::set_time(unix_nanos)
                {
                    log::warn!("cannot set the clock: {e}");
                }
            }
            Message::Power { action } => {
                // Answer first: the shutdown may stop this process.
                let _ = deferred_tx.send(action);
            }
            Message::QueryInfo => send_info(&mut link)?,
            Message::NetTune { mac, queues } => {
                if let Err(e) = os::net_tune(mac, queues) {
                    log::info!("network tuning: {e}");
                }
            }
            Message::CameraStart { width, height, fourcc, fps } => {
                camera = match os::CameraSink::start(width, height, fourcc, fps) {
                    Ok(c) => Some(c),
                    Err(e) => {
                        link.send(&Message::Error { code: 2, text: &format!("camera: {e}") })?;
                        None
                    }
                };
            }
            Message::CameraFrame { slot, len, .. } => {
                if let (Some(cam), Some(data)) = (camera.as_mut(), link.read_slot(slot, len as usize))
                    && let Err(e) = cam.frame(&data)
                {
                    log::warn!("camera: {e}");
                }
                link.send(&Message::SurfaceRelease { slot })?;
            }
            Message::CameraStop => camera = None,
            _ => {}
        }
        while let Ok(action) = deferred_rx.try_recv() {
            if let Err(e) = os::power(action) {
                link.send(&Message::Error { code: 3, text: &format!("power: {e}") })?;
            }
        }
    }
    link.close();
    Ok(())
}

fn send_info(link: &mut Link) -> std::io::Result<()> {
    let info = os::guest_info();
    link.send(&Message::GuestInfo { os: info.os, os_name: &info.os_name, kernel: &info.kernel, hostname: &info.hostname, addresses: &info.addresses })?;
    if link.features & features::GPU_INFO != 0 {
        let gpu = os::gpu_info();
        link.send(&Message::GpuInfo { apis: gpu.apis, renderer: &gpu.renderer, driver: &gpu.driver })?;
    }
    Ok(())
}
