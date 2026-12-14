//! The Windows service, and the session helper it keeps running in the console session.

use crate::service::Sessions;
use cube_protocol::Message;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows::Win32::Security::{
    DuplicateTokenEx, SECURITY_ATTRIBUTES, SecurityImpersonation, SetTokenInformation, TOKEN_ALL_ACCESS, TokenPrimary, TokenSessionId,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess,
};
use windows::core::{PCWSTR, PWSTR};
use windows_service::service::{
    ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode, ServiceInfo, ServiceStartType, ServiceState, ServiceStatus,
    ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

const NAME: &str = "CubeAgent";
const DISPLAY_NAME: &str = "VirtualCUBE Guest Agent";
const STILL_ACTIVE: u32 = 259;

define_windows_service!(ffi_service_main, service_main);

pub fn run_service() -> ExitCode {
    match service_dispatcher::start(NAME, ffi_service_main) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cube-agent: not started by the service manager ({e}); use `sc start {NAME}`");
            ExitCode::FAILURE
        }
    }
}

fn service_main(_args: Vec<OsString>) {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            flag.store(true, Ordering::SeqCst);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(status) = service_control_handler::register(NAME, handler) else { return };
    let set = |state, accept| {
        let _ = status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accept,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::from_secs(5),
            process_id: None,
        });
    };
    set(ServiceState::Running, ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN);
    let mut sessions = SessionSpawner::new();
    crate::service::run(&stop, &mut sessions);
    sessions.kill();
    set(ServiceState::Stopped, ServiceControlAccept::empty());
}

pub fn install_service() -> ExitCode {
    let result = (|| -> windows_service::Result<()> {
        let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
        let info = ServiceInfo {
            name: NAME.into(),
            display_name: DISPLAY_NAME.into(),
            service_type: ServiceType::OWN_PROCESS,
            start_type: ServiceStartType::AutoStart,
            error_control: ServiceErrorControl::Normal,
            executable_path: std::env::current_exe().map_err(windows_service::Error::Winapi)?,
            launch_arguments: vec!["service".into()],
            dependencies: vec![],
            account_name: None,
            account_password: None,
        };
        let service = manager.create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::START)?;
        service.set_description("Connects this machine to VirtualCUBE through the CUBE device: clipboard, display, time, power and GPU information.")?;
        service.start::<&str>(&[])?;
        Ok(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cube-agent: install: {e}");
            ExitCode::FAILURE
        }
    }
}

pub fn uninstall_service() -> ExitCode {
    let result = (|| -> windows_service::Result<()> {
        let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
        let service = manager.open_service(NAME, ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS)?;
        let _ = service.stop();
        service.delete()
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cube-agent: uninstall: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The session helper, run as LocalSystem in the console session so that it can reach the
/// user's desktop (and the secure desktop of UAC and the lock screen) and the device.
struct Child {
    process: HANDLE,
    session: u32,
    /// Frames for the helper's standard input, written by a thread of their own so that a
    /// helper busy with something slow (a display mode change) does not hold the service.
    stdin: mpsc::SyncSender<Vec<u8>>,
    started: Instant,
}

unsafe impl Send for Child {}

/// Frames queued for a helper before newer ones are dropped.
const CHILD_QUEUE: usize = 1024;

struct SessionSpawner {
    child: Option<Child>,
    inbox: mpsc::Receiver<Vec<u8>>,
    inbox_tx: mpsc::Sender<Vec<u8>>,
    /// When to try starting a helper next, and how long to wait after that one fails.
    next_try: Instant,
    delay: Duration,
}

impl SessionSpawner {
    fn new() -> Self {
        let (inbox_tx, inbox) = mpsc::channel();
        Self { child: None, inbox, inbox_tx, next_try: Instant::now(), delay: Duration::from_secs(1) }
    }

    fn alive(&self) -> bool {
        let Some(c) = &self.child else { return false };
        let mut code = 0u32;
        // SAFETY: the process handle is owned by `c`.
        let ok = unsafe { GetExitCodeProcess(c.process, &mut code) }.is_ok();
        ok && code == STILL_ACTIVE && c.session == unsafe { WTSGetActiveConsoleSessionId() }
    }

    fn kill(&mut self) {
        if let Some(c) = self.child.take() {
            // SAFETY: handles owned by `c`.
            unsafe {
                let _ = TerminateProcess(c.process, 0);
                let _ = CloseHandle(c.process);
            }
        }
    }

    /// A helper failed (would not start, or ended soon after): wait longer before the next.
    fn backoff(&mut self) {
        self.next_try = Instant::now() + self.delay;
        self.delay = (self.delay * 2).min(Duration::from_secs(30));
    }

    /// Starts the helper in the active console session, if there is one.
    fn ensure(&mut self) {
        if self.alive() {
            if self.child.as_ref().is_some_and(|c| c.started.elapsed() > Duration::from_secs(30)) {
                self.delay = Duration::from_secs(1);
            }
            return;
        }
        if let Some(c) = &self.child {
            // It ended (or the console moved to another session).
            if c.started.elapsed() < Duration::from_secs(10) {
                self.backoff();
            }
        }
        self.kill();
        if Instant::now() < self.next_try {
            return;
        }
        // SAFETY: plain call.
        let session = unsafe { WTSGetActiveConsoleSessionId() };
        if session == u32::MAX {
            return;
        }
        match spawn(session, self.inbox_tx.clone()) {
            Ok(c) => self.child = Some(c),
            Err(e) => {
                log::warn!("cannot start the session helper: {e}");
                self.backoff();
            }
        }
    }
}

fn spawn(session: u32, inbox: mpsc::Sender<Vec<u8>>) -> io::Result<Child> {
    let err = |e: windows::core::Error| io::Error::other(e.to_string());
    // Every handle made here is owned, so each one is closed on every way out.
    let owned = |h: HANDLE| unsafe { OwnedHandle::from_raw_handle(h.0) };
    let raw = |h: &OwnedHandle| HANDLE(h.as_raw_handle());
    // SAFETY: Win32 calls on handles created and owned here; the child inherits only the two
    // pipe ends marked inheritable.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut token).map_err(err)?;
        let token = owned(token);
        let mut primary = HANDLE::default();
        DuplicateTokenEx(raw(&token), TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut primary).map_err(err)?;
        let primary = owned(primary);
        drop(token);
        SetTokenInformation(raw(&primary), TokenSessionId, (&session as *const u32).cast(), 4).map_err(err)?;

        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: true.into(),
        };
        let (mut in_read, mut in_write, mut out_read, mut out_write) = (HANDLE::default(), HANDLE::default(), HANDLE::default(), HANDLE::default());
        CreatePipe(&mut in_read, &mut in_write, Some(&sa), 0).map_err(err)?;
        let (in_read, in_write) = (owned(in_read), owned(in_write));
        CreatePipe(&mut out_read, &mut out_write, Some(&sa), 0).map_err(err)?;
        let (out_read, out_write) = (owned(out_read), owned(out_write));
        SetHandleInformation(raw(&in_write), HANDLE_FLAG_INHERIT.0, Default::default()).map_err(err)?;
        SetHandleInformation(raw(&out_read), HANDLE_FLAG_INHERIT.0, Default::default()).map_err(err)?;

        let exe = std::env::current_exe()?;
        let exe_w = super::wide(&exe.to_string_lossy());
        let mut cmdline = super::wide(&format!("\"{}\" session", exe.display()));
        let mut desktop = super::wide("winsta0\\default");
        let si = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: raw(&in_read),
            hStdOutput: raw(&out_write),
            // Not the output pipe: log lines would corrupt the framed messages.
            hStdError: HANDLE::default(),
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessAsUserW(
            Some(raw(&primary)),
            PCWSTR(exe_w.as_ptr()),
            Some(PWSTR(cmdline.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        )
        .map_err(err)?;
        // The child has its ends now; with ours closed, each side sees the other go away.
        drop((primary, in_read, out_write));
        let _ = CloseHandle(pi.hThread);

        let stdout = File::from(out_read);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(frame)) = crate::ipc::read_frame(&mut reader) {
                if inbox.send(frame).is_err() {
                    break;
                }
            }
        });
        let mut stdin = File::from(in_write);
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(CHILD_QUEUE);
        std::thread::spawn(move || {
            for frame in rx {
                if stdin.write_all(&frame).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        Ok(Child { process: pi.hProcess, session, stdin: tx, started: Instant::now() })
    }
}

impl Sessions for SessionSpawner {
    fn send(&mut self, msg: &Message<'_>) -> bool {
        self.ensure();
        let Some(c) = self.child.as_mut() else { return false };
        let Ok(frame) = crate::ipc::frame(msg) else { return false };
        match c.stdin.try_send(frame) {
            Ok(()) => true,
            Err(mpsc::TrySendError::Full(_)) => {
                log::debug!("the session helper is behind; a message to it was dropped");
                true
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.kill();
                false
            }
        }
    }

    fn drain(&mut self) -> Vec<Vec<u8>> {
        self.ensure();
        self.inbox.try_iter().collect()
    }
}
