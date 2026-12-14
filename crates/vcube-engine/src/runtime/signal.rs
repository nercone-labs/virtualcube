//! A change counter that threads bump and others wait on.
//!
//! The reader threads (display, guest agent, QEMU's events) bump a [`Signal`] when something
//! changed; whoever shows it waits for the count to move instead of polling, so an idle
//! machine costs nothing and a busy one wakes a waiter once per round, however many changes
//! arrive meanwhile.

use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Signal {
    seq: AtomicU64,
    closed: AtomicBool,
    lock: Mutex<()>,
    cv: Condvar,
}

impl Signal {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// The current count; pass it to [`Signal::wait_changed`] to wait for the next change.
    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    /// Something changed: wakes every waiter.
    pub fn notify(&self) {
        self.seq.fetch_add(1, Ordering::AcqRel);
        // Taken so a waiter between its check and its wait cannot miss this.
        let _g = self.lock.lock();
        self.cv.notify_all();
    }

    /// Nothing will change any more: waiters return, now and later.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify();
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Waits until the count differs from `seen`, at most `timeout`. Returns the new count,
    /// or `None` when the signal is closed or the time ran out.
    pub fn wait_changed(&self, seen: u64, timeout: Duration) -> Option<u64> {
        let deadline = Instant::now() + timeout;
        let mut g = self.lock.lock();
        loop {
            if self.is_closed() {
                return None;
            }
            let now = self.seq();
            if now != seen {
                return Some(now);
            }
            if self.cv.wait_until(&mut g, deadline).timed_out() {
                let now = self.seq();
                return (now != seen && !self.is_closed()).then_some(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wakes_on_change_and_close() {
        let s = Signal::new();
        let seen = s.seq();
        assert_eq!(s.wait_changed(seen, Duration::from_millis(10)), None);
        let t = {
            let s = s.clone();
            std::thread::spawn(move || s.wait_changed(seen, Duration::from_secs(10)))
        };
        std::thread::sleep(Duration::from_millis(20));
        s.notify();
        assert_eq!(t.join().unwrap(), Some(1));
        let t = {
            let s = s.clone();
            std::thread::spawn(move || s.wait_changed(1, Duration::from_secs(10)))
        };
        std::thread::sleep(Duration::from_millis(20));
        s.close();
        assert_eq!(t.join().unwrap(), None);
        assert!(s.is_closed());
    }
}
