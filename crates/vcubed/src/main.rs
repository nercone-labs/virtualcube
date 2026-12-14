//! `vcubed`, VirtualCUBE's engine: runs the user's virtual machines and serves the API that
//! `vcube` and the window use, on `$XDG_RUNTIME_DIR/virtualcube/engine.sock`.
//!
//! Clients start it when it is not running (`--idle-exit`: it then exits when no client is
//! connected and no machine runs); `vcubed.service` runs it for the whole session instead,
//! which starts the machines marked to start with it.

#[cfg(target_os = "linux")]
mod server;

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("vcubed runs on Linux only");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn main() {
    linux::main()
}

#[cfg(target_os = "linux")]
mod linux {
    use super::server::{self, Server};
    use parking_lot::Mutex;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use vcube_engine::engine::Engine;
    use vcube_engine::settings::Settings;

    const HELP: &str = "\
vcubed: VirtualCUBE's engine, which runs your virtual machines.

Usage: vcubed [OPTIONS]

Options:
      --socket PATH   Listen on PATH instead of $XDG_RUNTIME_DIR/virtualcube/engine.sock
      --idle-exit     Exit when no client is connected and no machine runs
  -v, --verbose       Log more (VCUBE_LOG=debug does the same)
  -h, --help          Print this help
  -V, --version       Print the version

The command line (vcube) and the window (virtualcube) start the engine when they need it.";

    struct Options {
        socket: PathBuf,
        idle_exit: bool,
        verbose: bool,
    }

    fn options() -> Result<Options, lexopt::Error> {
        use lexopt::prelude::*;
        let mut o = Options { socket: vcube_api::paths::socket_path(), idle_exit: false, verbose: false };
        let mut p = lexopt::Parser::from_env();
        while let Some(arg) = p.next()? {
            match arg {
                Long("socket") => o.socket = p.value()?.into(),
                Long("idle-exit") => o.idle_exit = true,
                Short('v') | Long("verbose") => o.verbose = true,
                Short('h') | Long("help") => {
                    println!("{HELP}");
                    std::process::exit(0);
                }
                Short('V') | Long("version") => {
                    println!("vcubed {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                _ => return Err(arg.unexpected()),
            }
        }
        Ok(o)
    }

    /// Writes the log to the state directory (the previous run's is kept as `.1`), and to
    /// standard error when that is a terminal or the journal.
    struct LogSink {
        file: Option<std::fs::File>,
        stderr: bool,
    }

    impl Write for LogSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if let Some(f) = &mut self.file {
                let _ = f.write_all(buf);
            }
            if self.stderr {
                let _ = std::io::stderr().write_all(buf);
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            if let Some(f) = &mut self.file {
                let _ = f.flush();
            }
            Ok(())
        }
    }

    fn init_log(verbose: bool) -> Option<PathBuf> {
        use std::io::IsTerminal;
        let dir = vcube_api::paths::state_dir();
        let path = dir.as_ref().map(|d| d.join("engine.log"));
        let file = path.as_ref().and_then(|p| {
            std::fs::create_dir_all(p.parent()?).ok()?;
            if p.exists() {
                let _ = std::fs::rename(p, p.with_extension("log.1"));
            }
            std::fs::File::create(p).ok()
        });
        let journal = std::env::var_os("JOURNAL_STREAM").is_some();
        let sink = LogSink { file, stderr: std::io::stderr().is_terminal() || journal };
        let default = if verbose { "debug" } else { "info" };
        env_logger::Builder::from_env(env_logger::Env::new().filter_or("VCUBE_LOG", default)).target(env_logger::Target::Pipe(Box::new(sink))).init();
        path
    }

    /// Blocks the signals the engine handles, in every thread started after this; one thread
    /// waits for them.
    fn block_signals() -> libc::sigset_t {
        // SAFETY: a sigset_t filled by sigemptyset/sigaddset, then installed for this thread
        // (threads made later inherit it).
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            for s in [libc::SIGTERM, libc::SIGINT] {
                libc::sigaddset(&mut set, s);
            }
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
            // A client that disconnects mid-write must not end the engine, nor a terminal
            // that closes: machines outlive both.
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            set
        }
    }

    /// Holds `engine.lock` in the socket's directory, so one engine runs per user and
    /// socket.
    fn single_instance(socket: &std::path::Path) -> Option<std::fs::File> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::DirBuilderExt;
        let dir = socket.parent()?;
        let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
        let name = format!("{}.lock", socket.file_name()?.to_string_lossy());
        let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(name)).ok()?;
        // SAFETY: a plain system call on a descriptor this process owns.
        (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(file)
    }

    pub fn main() {
        let o = match options() {
            Ok(o) => o,
            Err(e) => {
                eprintln!("vcubed: {e}\n\n{HELP}");
                std::process::exit(2);
            }
        };
        if o.idle_exit {
            // Started by a client: leave its session, so its terminal's end is not ours.
            // SAFETY: a plain system call; it fails harmlessly when already a session leader.
            unsafe { libc::setsid() };
        }
        let signals = block_signals();
        let log_path = init_log(o.verbose);
        // Another engine holds the lock: it serves (two clients started one at once), or it
        // is shutting its machines down before it exits, and this one takes over after.
        let _lock = loop {
            if let Some(l) = single_instance(&o.socket) {
                break l;
            }
            if std::os::unix::net::UnixStream::connect(&o.socket).is_ok() {
                log::info!("an engine already runs for {}", o.socket.display());
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let settings = Settings::load();
        let idle_exit_s = settings.idle_exit_s;
        let engine = match Engine::new(settings) {
            Ok(e) => e,
            Err(e) => {
                log::error!("{e}");
                std::process::exit(1);
            }
        };
        let listener = match server::from_systemd().map(Ok).unwrap_or_else(|| server::bind(&o.socket)) {
            Ok(l) => l,
            Err(e) => {
                log::error!("cannot listen on {}: {e}", o.socket.display());
                std::process::exit(1);
            }
        };
        log::info!(
            "VirtualCUBE engine {} (pid {}) on {}{}",
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            o.socket.display(),
            log_path.map(|p| format!(", log {}", p.display())).unwrap_or_default()
        );
        {
            let host = engine.host();
            for q in &host.caps.qemus {
                log::info!("QEMU {} at {}: {}", q.version_text, q.path.display(), q.feature_names().join(" "));
            }
        }

        let (exit_tx, exit_rx) = crossbeam_channel::bounded::<()>(4);
        let server = Arc::new(Server {
            engine: engine.clone(),
            socket: o.socket.clone(),
            connections: AtomicUsize::new(0),
            last_activity: Mutex::new(Instant::now()),
            exit: exit_tx.clone(),
        });
        {
            let server = server.clone();
            std::thread::Builder::new().name("accept".into()).spawn(move || server::serve(server, listener)).expect("the accept thread starts");
        }
        {
            let exit = exit_tx.clone();
            std::thread::Builder::new()
                .name("signals".into())
                .spawn(move || {
                    let mut sig = 0;
                    // SAFETY: waits for one of the blocked signals.
                    while unsafe { libc::sigwait(&signals, &mut sig) } == 0 {
                        log::info!("signal {sig}: stopping");
                        let _ = exit.send(());
                    }
                })
                .expect("the signal thread starts");
        }
        engine.autostart();

        // Wait for an exit: asked, signalled, or idle.
        loop {
            match exit_rx.recv_timeout(Duration::from_secs(1)) {
                Ok(()) => break,
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            }
            if o.idle_exit
                && server.connections.load(Ordering::SeqCst) == 0
                && engine.running_count() == 0
                && server.last_activity.lock().elapsed() >= Duration::from_secs(idle_exit_s.max(1))
            {
                log::info!("idle: exiting");
                break;
            }
        }
        // Stop listening first, so no client starts a machine meanwhile.
        let _ = std::fs::remove_file(&o.socket);
        engine.shutdown_all();
        log::info!("stopped");
    }
}
