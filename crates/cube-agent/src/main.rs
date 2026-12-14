//! cube-agent: the VirtualCUBE guest agent.
//!
//! ```text
//! cube-agent service    the system service: owns the CUBE device (root / LocalSystem)
//! cube-agent session    the helper in a user's desktop (Linux: started by the desktop's
//!                       autostart; Windows: started by the service in the console session)
//! cube-agent status     shows whether the device is there and what it offers
//! cube-agent probe      exits with success when the device is there (for the systemd
//!                       unit's ExecCondition)
//! cube-agent install    Windows: registers the service (the MSI does this)
//! cube-agent uninstall  Windows: removes it
//! ```

mod ipc;
mod link;
mod os;
mod service;
mod session;
mod transport;

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: cube-agent service|session|status|probe{}", if cfg!(windows) { "|install|uninstall" } else { "" });
    ExitCode::FAILURE
}

fn status() -> ExitCode {
    match os::open_transport() {
        Ok(t) => {
            use cube_protocol::pci::reg;
            let version = t.read_reg(reg::VERSION);
            let host = t.read_reg64(reg::HOST_FEATURES_LO);
            let shm = t.read_reg64(reg::SHM_SIZE_LO);
            println!("CUBE device: protocol {}.{}", cube_protocol::version_major(version), cube_protocol::version_minor(version));
            println!("host features: {host:#x}; this agent: {:#x}", os::FEATURES);
            println!("shared memory: {} MiB", shm >> 20);
            println!("driver status: {:#x}", t.read_reg(reg::STATUS));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("cube-agent: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "linux")]
fn service_main() -> ExitCode {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Set by SIGTERM and SIGINT; the service checks it at least every tenth of a second.
    static STOP: AtomicBool = AtomicBool::new(false);
    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
        unsafe { libc::signal(signal, on_signal as *const () as libc::sighandler_t) };
    }
    let mut sessions = match os::SessionServer::bind() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cube-agent: session socket: {e}");
            return ExitCode::FAILURE;
        }
    };
    service::run(&STOP, &mut sessions);
    ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
fn session_main() -> ExitCode {
    // The service may start after the desktop; keep trying.
    loop {
        match os::connect_service() {
            Ok((r, w)) => {
                log::info!("connected to the service");
                session::run(r, w);
                log::info!("the service went away; reconnecting");
            }
            Err(e) => log::debug!("service: {e}"),
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

#[cfg(windows)]
fn service_main() -> ExitCode {
    os::run_service()
}

#[cfg(windows)]
fn session_main() -> ExitCode {
    // Started by the service, which talks to it over the standard streams.
    session::run(Box::new(std::io::stdin()), Box::new(std::io::stdout()));
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).target(env_logger::Target::Stderr).init();
    let mut parser = lexopt::Parser::from_env();
    let command = match parser.next() {
        Ok(Some(lexopt::Arg::Value(v))) => v.to_string_lossy().into_owned(),
        _ => return usage(),
    };
    match command.as_str() {
        "service" => service_main(),
        "session" => session_main(),
        "status" => status(),
        "probe" => {
            if os::probe() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        #[cfg(windows)]
        "install" => os::install_service(),
        #[cfg(windows)]
        "uninstall" => os::uninstall_service(),
        _ => usage(),
    }
}
