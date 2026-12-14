//! Child processes (QEMU and its sidecars) that end with VirtualCUBE, and that can be waited
//! for and signalled without racing the reuse of their process ID.
//!
//! The CUBE device lives in this process, so a QEMU left behind by a crash would run a
//! machine nobody can reach. Children get `PR_SET_PDEATHSIG`, which fires when the *thread*
//! that forked them ends; every child is therefore forked by one launcher thread that lives as
//! long as the process.

use parking_lot::{Condvar, Mutex};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

type Job = (Command, mpsc::Sender<io::Result<Child>>);

fn launcher() -> &'static Mutex<mpsc::Sender<Job>> {
    static LAUNCHER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    LAUNCHER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("vcube-launcher".into())
            .spawn(move || {
                for (mut cmd, reply) in rx {
                    let _ = reply.send(tied(&mut cmd).spawn());
                }
            })
            .expect("launcher thread starts");
        Mutex::new(tx)
    })
}

/// Makes `cmd`'s process get SIGTERM when the launcher thread (that is, VirtualCUBE) ends.
fn tied(cmd: &mut Command) -> &mut Command {
    let parent = std::process::id() as libc::pid_t;
    // SAFETY: the closure runs between fork and exec and only makes async-signal-safe calls.
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong) != 0 {
                return Err(io::Error::last_os_error());
            }
            // The parent may have ended before prctl.
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            Ok(())
        })
    }
}

/// A child process, reaped by a thread of its own.
pub struct Process {
    pid: u32,
    /// A pidfd, which keeps naming this process after it ends (Linux 5.3 and later).
    pidfd: Option<OwnedFd>,
    exit: Arc<(Mutex<Option<ExitStatus>>, Condvar)>,
}

impl Process {
    /// Starts `cmd`, tied to this process's life.
    pub fn spawn(cmd: Command, name: &str) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        launcher().lock().send((cmd, tx)).map_err(|_| io::Error::other("the launcher thread is gone"))?;
        let mut child = rx.recv().map_err(|_| io::Error::other("the launcher thread is gone"))??;
        let pid = child.id();
        // SAFETY: a plain system call; a negative result is an error.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::c_long, 0 as libc::c_long) };
        // SAFETY: a new descriptor this process owns.
        let pidfd = (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd as i32) });
        let exit = Arc::new((Mutex::new(None), Condvar::new()));
        let reaped = exit.clone();
        std::thread::Builder::new().name(format!("wait-{name}")).spawn(move || {
            // Waits without reaping, so the process ID stays this process's until the end
            // is recorded; it is reaped with the lock held, which `signal` takes too.
            loop {
                // SAFETY: a zeroed siginfo_t for the kernel to fill.
                let r = unsafe {
                    let mut info: libc::siginfo_t = std::mem::zeroed();
                    libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT)
                };
                if r == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    break;
                }
            }
            let mut exit = reaped.0.lock();
            *exit = Some(child.wait().unwrap_or_else(|_| ExitStatus::from_raw(-1)));
            drop(exit);
            reaped.1.notify_all();
        })?;
        Ok(Self { pid, pidfd, exit })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// How it ended, once it has.
    pub fn exit_status(&self) -> Option<ExitStatus> {
        *self.exit.0.lock()
    }

    /// Waits until it ends, up to `timeout` (forever with `None`).
    pub fn wait(&self, timeout: Option<Duration>) -> Option<ExitStatus> {
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut status = self.exit.0.lock();
        while status.is_none() {
            match deadline {
                Some(d) => {
                    if self.exit.1.wait_until(&mut status, d).timed_out() {
                        break;
                    }
                }
                None => self.exit.1.wait(&mut status),
            }
        }
        *status
    }

    /// Sends `signal`, unless it has ended.
    pub fn signal(&self, signal: i32) {
        // The reaper reaps only while holding this lock, after which the status is recorded:
        // with the lock held and no status, the process is running or a zombie, and its ID
        // (and the pidfd) still name it.
        let status = self.exit.0.lock();
        if status.is_some() {
            return;
        }
        match &self.pidfd {
            // SAFETY: plain system calls on a descriptor this process owns.
            Some(fd) => unsafe {
                libc::syscall(libc::SYS_pidfd_send_signal, fd.as_raw_fd() as libc::c_long, signal as libc::c_long, 0usize, 0 as libc::c_long);
            },
            // Without pidfds: not reaped (see above), so its ID is still its own.
            None => unsafe {
                libc::kill(self.pid as libc::pid_t, signal);
            },
        }
    }

    /// Asks it to end (SIGTERM), then kills it after `grace`.
    pub fn terminate(&self, grace: Duration) {
        self.signal(libc::SIGTERM);
        if self.wait(Some(grace)).is_none() {
            self.signal(libc::SIGKILL);
            self.wait(Some(Duration::from_secs(5)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_wait_and_kill() {
        let p = Process::spawn(Command::new("true"), "true").unwrap();
        assert!(p.wait(Some(Duration::from_secs(5))).unwrap().success());
        let mut sleep = Command::new("sleep");
        sleep.arg("60");
        let p = Process::spawn(sleep, "sleep").unwrap();
        assert!(p.wait(Some(Duration::from_millis(50))).is_none());
        p.terminate(Duration::from_secs(5));
        assert_eq!(p.exit_status().unwrap().signal(), Some(libc::SIGTERM));
        // Signalling an ended process does nothing.
        p.signal(libc::SIGKILL);
    }
}
