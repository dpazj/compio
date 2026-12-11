#![allow(dead_code, unused_imports, unused_macros)]

use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

struct TrackedWaker {
    woken: AtomicBool,
}

impl Wake for TrackedWaker {
    fn wake(self: Arc<Self>) {
        self.woken.store(true, Ordering::SeqCst);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.store(true, Ordering::SeqCst);
    }
}

pub struct Spawn<F> {
    future: Pin<Box<F>>,
    state: Arc<TrackedWaker>,
    waker: Waker,
}

pub fn spawn<F: Future>(future: F) -> Spawn<F> {
    let state = Arc::new(TrackedWaker {
        woken: AtomicBool::new(false),
    });
    let waker = Waker::from(state.clone());
    Spawn {
        future: Box::pin(future),
        state,
        waker,
    }
}

impl<F: Future> Spawn<F> {
    pub fn poll(&mut self) -> Poll<F::Output> {
        self.state.woken.store(false, Ordering::SeqCst);
        let mut cx = Context::from_waker(&self.waker);
        self.future.as_mut().poll(&mut cx)
    }

    pub fn is_woken(&self) -> bool {
        self.state.woken.load(Ordering::SeqCst)
    }
}

macro_rules! assert_pending {
    ($e:expr) => {{
        match $e {
            std::task::Poll::Pending => {}
            std::task::Poll::Ready(v) => panic!("expected Pending, got Ready({v:?})"),
        }
    }};
}

macro_rules! assert_ready {
    ($e:expr) => {{
        match $e {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("expected Ready, got Pending"),
        }
    }};
}

macro_rules! assert_ready_ok {
    ($e:expr) => {{
        match $e {
            std::task::Poll::Ready(Ok(v)) => v,
            std::task::Poll::Ready(Err(err)) => {
                panic!("expected Ready(Ok(_)), got Ready(Err({err:?}))")
            }
            std::task::Poll::Pending => panic!("expected Ready(Ok(_)), got Pending"),
        }
    }};
}

macro_rules! assert_ready_err {
    ($e:expr) => {{
        match $e {
            std::task::Poll::Ready(Err(err)) => err,
            std::task::Poll::Ready(Ok(v)) => {
                panic!("expected Ready(Err(_)), got Ready(Ok({v:?}))")
            }
            std::task::Poll::Pending => panic!("expected Ready(Err(_)), got Pending"),
        }
    }};
}

macro_rules! assert_elapsed {
    ($start:expr, $dur:expr) => {{
        let elapsed = $start.elapsed();
        let dur: std::time::Duration = $dur;
        assert!(
            elapsed >= dur,
            "actual = {:?}, expected = {:?}",
            elapsed,
            dur
        );
        assert!(
            elapsed < dur + std::time::Duration::from_millis(1),
            "actual = {:?}, expected = {:?}",
            elapsed,
            dur
        );
    }};
}

pub(crate) use assert_elapsed;
pub(crate) use assert_pending;
pub(crate) use assert_ready;
pub(crate) use assert_ready_err;
pub(crate) use assert_ready_ok;
