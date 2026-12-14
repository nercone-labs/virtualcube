//! A client of QEMU's machine protocol (QMP): JSON commands and events over a Unix socket.

use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// An asynchronous event of QEMU: `SHUTDOWN`, `RESET`, `STOP`, `RESUME`, `DEVICE_DELETED`...
#[derive(Clone, Debug, PartialEq)]
pub struct QmpEvent {
    pub name: String,
    pub data: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum QmpError {
    #[error("QMP: {0}")]
    Io(#[from] io::Error),
    #[error("QEMU refused: {class}: {desc}")]
    Refused { class: String, desc: String },
    #[error("QEMU closed the connection")]
    Closed,
    #[error("QEMU did not answer in time")]
    Timeout,
}

type Pending = Arc<Mutex<HashMap<u64, crossbeam_channel::Sender<Result<Value, QmpError>>>>>;

/// A QMP connection. Commands may be sent from any thread.
pub struct Qmp {
    writer: Mutex<UnixStream>,
    pending: Pending,
    /// Set by the reader when the connection ends, before it fails the pending commands.
    closed: Arc<AtomicBool>,
    next_id: Mutex<u64>,
}

/// How long a command waits for its answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

impl Qmp {
    /// Connects, retrying until `timeout` while QEMU creates the socket, and negotiates
    /// capabilities. Events go to the returned receiver.
    pub fn connect(path: &Path, timeout: Duration) -> Result<(Self, crossbeam_channel::Receiver<QmpEvent>), QmpError> {
        let deadline = std::time::Instant::now() + timeout;
        let stream = loop {
            match UnixStream::connect(path) {
                Ok(s) => break s,
                Err(e) if std::time::Instant::now() < deadline && matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e.into()),
            }
        };
        // A QEMU that stops answering must not hang the caller: the greeting is awaited until
        // the deadline, and writes give up after a while (commands are short lines).
        let remaining = deadline.saturating_duration_since(std::time::Instant::now()).max(Duration::from_millis(100));
        stream.set_read_timeout(Some(remaining))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut greeting = String::new();
        reader.read_line(&mut greeting).map_err(|e| if e.kind() == io::ErrorKind::WouldBlock { QmpError::Timeout } else { e.into() })?;
        if !greeting.contains("\"QMP\"") {
            return Err(QmpError::Io(io::Error::new(io::ErrorKind::InvalidData, "not a QMP greeting")));
        }
        // The timeout belongs to the socket, which both halves share: events may be far apart.
        reader.get_ref().set_read_timeout(None)?;
        let pending: Pending = Arc::default();
        let closed = Arc::new(AtomicBool::new(false));
        let (events_tx, events) = crossbeam_channel::unbounded();
        {
            let pending = pending.clone();
            let closed = closed.clone();
            std::thread::Builder::new().name("qmp-reader".into()).spawn(move || {
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    if let Some(name) = v.get("event").and_then(Value::as_str) {
                        let _ = events_tx.send(QmpEvent { name: name.to_owned(), data: v.get("data").cloned().unwrap_or(Value::Null) });
                    } else if let Some(id) = v.get("id").and_then(Value::as_u64)
                        && let Some(tx) = pending.lock().remove(&id)
                    {
                        let result = if let Some(r) = v.get("return") {
                            Ok(r.clone())
                        } else {
                            let e = v.get("error").cloned().unwrap_or_default();
                            Err(QmpError::Refused { class: e["class"].as_str().unwrap_or("").to_owned(), desc: e["desc"].as_str().unwrap_or("").to_owned() })
                        };
                        let _ = tx.send(result);
                    }
                }
                closed.store(true, Ordering::SeqCst);
                for (_, tx) in pending.lock().drain() {
                    let _ = tx.send(Err(QmpError::Closed));
                }
            })?;
        }
        let qmp = Self { writer: Mutex::new(stream), pending, closed, next_id: Mutex::new(1) };
        qmp.execute("qmp_capabilities", Value::Null)?;
        Ok((qmp, events))
    }

    /// Runs a command and returns its result.
    pub fn execute(&self, command: &str, arguments: Value) -> Result<Value, QmpError> {
        self.execute_with_timeout(command, arguments, ANSWER_TIMEOUT)
    }

    /// Runs a command and returns its result, waiting up to `timeout` for it.
    pub fn execute_with_timeout(&self, command: &str, arguments: Value, timeout: Duration) -> Result<Value, QmpError> {
        let id = {
            let mut next = self.next_id.lock();
            *next += 1;
            *next
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.pending.lock().insert(id, tx);
        // The reader sets `closed` before it fails what is pending: a command inserted after
        // that is failed here instead of waiting out its timeout.
        if self.closed.load(Ordering::SeqCst) {
            self.pending.lock().remove(&id);
            return Err(QmpError::Closed);
        }
        let mut msg = json!({"execute": command, "id": id});
        if !arguments.is_null() {
            msg["arguments"] = arguments;
        }
        let mut line = msg.to_string();
        line.push('\n');
        if let Err(e) = self.writer.lock().write_all(line.as_bytes()) {
            self.pending.lock().remove(&id);
            return Err(e.into());
        }
        match rx.recv_timeout(timeout) {
            Ok(result) => result,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                self.pending.lock().remove(&id);
                Err(QmpError::Timeout)
            }
            Err(_) => Err(QmpError::Closed),
        }
    }

    /// The host thread IDs of the virtual CPUs, in order.
    pub fn vcpu_threads(&self) -> Result<Vec<i32>, QmpError> {
        let cpus = self.execute("query-cpus-fast", Value::Null)?;
        let mut list: Vec<(i64, i32)> =
            cpus.as_array().into_iter().flatten().filter_map(|c| Some((c.get("cpu-index")?.as_i64()?, c.get("thread-id")?.as_i64()? as i32))).collect();
        list.sort();
        Ok(list.into_iter().map(|(_, t)| t).collect())
    }

    /// Whether the guest is running (not paused).
    pub fn running(&self) -> Result<bool, QmpError> {
        Ok(self.execute("query-status", Value::Null)?.get("running").and_then(Value::as_bool).unwrap_or(false))
    }
}

impl Drop for Qmp {
    fn drop(&mut self) {
        // Ends the reader thread, which holds the other half of the stream.
        let _ = self.writer.lock().shutdown(std::net::Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    #[test]
    fn talks_to_a_fake_qemu() {
        let dir = std::env::temp_dir().join(format!("vcube-qmp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("qmp.sock");
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(b"{\"QMP\": {\"version\": {}, \"capabilities\": []}}\n").unwrap();
            let mut reader = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            for _ in 0..3 {
                line.clear();
                reader.read_line(&mut line).unwrap();
                let v: Value = serde_json::from_str(&line).unwrap();
                let id = v["id"].clone();
                let reply = match v["execute"].as_str().unwrap() {
                    "query-cpus-fast" => json!({"return": [{"cpu-index": 1, "thread-id": 202}, {"cpu-index": 0, "thread-id": 101}], "id": id}),
                    "bogus" => json!({"error": {"class": "CommandNotFound", "desc": "nope"}, "id": id}),
                    _ => json!({"return": {}, "id": id}),
                };
                s.write_all(b"{\"event\": \"RESUME\", \"data\": {}}\n").unwrap();
                s.write_all(format!("{reply}\n").as_bytes()).unwrap();
            }
            let mut rest = Vec::new();
            let _ = s.read_to_end(&mut rest);
        });
        let (qmp, events) = Qmp::connect(&path, Duration::from_secs(5)).unwrap();
        assert_eq!(qmp.vcpu_threads().unwrap(), vec![101, 202]);
        assert!(matches!(qmp.execute("bogus", Value::Null), Err(QmpError::Refused { class, .. }) if class == "CommandNotFound"));
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap().name, "RESUME");
        drop(qmp);
        server.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
