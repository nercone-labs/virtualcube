//! Running a program with a deadline: a QEMU that hangs (a broken module, a display it
//! waits for) must not hang whoever asked it for its help text.

use std::io::{Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Runs `cmd` with `input` on its standard input, collects its standard output and error,
/// and kills it when it has not finished after `timeout` (the error is then
/// [`std::io::ErrorKind::TimedOut`]). Standard input is closed after `input`, or at once when
/// it is empty.
pub fn output_with_timeout(cmd: &mut Command, input: &[u8], timeout: Duration) -> std::io::Result<Output> {
    cmd.stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + timeout;

    // Threads for every pipe, so a child that fills one while it waits on another cannot
    // block it. They end when the child closes its ends, or when it is killed.
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        let _ = std::thread::Builder::new().name("probe-stdin".into()).spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let (tx, rx) = mpsc::channel::<(bool, Vec<u8>)>();
    let readers: [(bool, Option<Box<dyn Read + Send>>); 2] =
        [(true, child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>)), (false, child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>))];
    let mut pending = 0;
    for (is_stdout, pipe) in readers {
        let Some(mut pipe) = pipe else { continue };
        let tx = tx.clone();
        let spawned = std::thread::Builder::new().name("probe-read".into()).spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            let _ = tx.send((is_stdout, buf));
        });
        if spawned.is_ok() {
            pending += 1;
        }
    }
    drop(tx);

    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut timed_out = false;
    while pending > 0 {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok((true, buf)) => stdout = buf,
            Ok((false, buf)) => stderr = buf,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                timed_out = true;
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        pending -= 1;
    }
    // The pipes are closed; the child normally has exited or is about to.
    let status = loop {
        match child.try_wait()? {
            Some(status) => break Some(status),
            None if timed_out || Instant::now() >= deadline => break None,
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    match status {
        Some(status) => Ok(Output { status, stdout, stderr }),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("{:?} did not finish in {} s", cmd.get_program(), timeout.as_secs_f32())))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn output_and_input() {
        let out = output_with_timeout(Command::new("cat").arg("-"), b"hello", Duration::from_secs(10)).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, b"hello");
        let out = output_with_timeout(Command::new("sh").args(["-c", "echo err >&2; exit 3"]), b"", Duration::from_secs(10)).unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stderr, b"err\n");
    }

    #[test]
    fn kills_after_the_timeout() {
        let start = Instant::now();
        let err = output_with_timeout(Command::new("sleep").arg("30"), b"", Duration::from_millis(200)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn missing_program() {
        assert!(output_with_timeout(&mut Command::new("/nonexistent/vcube-test"), b"", Duration::from_secs(1)).is_err());
    }
}
