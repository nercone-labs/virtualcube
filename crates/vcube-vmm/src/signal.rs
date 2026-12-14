//! A change counter that threads bump and async code awaits.
//!
//! The reader threads (display, guest agent, QEMU's events) bump a [`Signal`] when something
//! changed; the user interface awaits [`Signal::changed`] instead of polling on a timer, so an
//! idle machine costs the interface nothing and a busy one wakes it once per change, however
//! many changes arrive before it runs.

use parking_lot::Mutex;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Waker};

#[derive(Default)]
pub struct Signal {
    seq: AtomicU64,
    closed: std::sync::atomic::AtomicBool,
    wakers: Mutex<Vec<Waker>>,
}

impl Signal {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// The current count; pass it to [`Signal::changed`] to wait for the next change.
    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    /// Something changed: wakes every waiter.
    pub fn notify(&self) {
        self.seq.fetch_add(1, Ordering::AcqRel);
        for w in std::mem::take(&mut *self.wakers.lock()) {
            w.wake();
        }
    }

    /// Nothing will change any more: waiters return, now and later.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify();
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Resolves when the count differs from `seen` (at once if it already does), with the new
    /// count, or `None` once the signal is closed.
    pub fn changed(self: &Arc<Self>, seen: u64) -> Changed {
        Changed { signal: self.clone(), seen }
    }
}

/// The future of [`Signal::changed`].
pub struct Changed {
    signal: Arc<Signal>,
    seen: u64,
}

impl Future for Changed {
    type Output = Option<u64>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let s = &self.signal;
        let check = || {
            if s.is_closed() {
                return Some(None);
            }
            let now = s.seq();
            (now != self.seen).then_some(Some(now))
        };
        if let Some(out) = check() {
            return Poll::Ready(out);
        }
        {
            let mut wakers = s.wakers.lock();
            if !wakers.iter().any(|w| w.will_wake(cx.waker())) {
                wakers.push(cx.waker().clone());
            }
        }
        // A notify between the first check and registering the waker is seen here.
        match check() {
            Some(out) => Poll::Ready(out),
            None => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Wake;

    struct Flag(std::sync::atomic::AtomicBool);
    impl Wake for Flag {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn wakes_on_change_and_close() {
        let s = Signal::new();
        let flag = Arc::new(Flag(Default::default()));
        let waker = Waker::from(flag.clone());
        let mut cx = Context::from_waker(&waker);
        let mut fut = Box::pin(s.changed(s.seq()));
        assert!(fut.as_mut().poll(&mut cx).is_pending());
        s.notify();
        assert!(flag.0.load(Ordering::SeqCst));
        assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(Some(1)));
        let mut fut = Box::pin(s.changed(1));
        assert!(fut.as_mut().poll(&mut cx).is_pending());
        s.close();
        assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(None));
    }
}
