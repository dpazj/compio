use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    task::Poll,
    time::Duration,
};

use super::Instant;
use crate::Runtime;

// Tracks whether any runtime has ever paused time, allowing `poll_with` to
// skip the paused-clock check without borrowing `TimerRuntime` when
// `test-util` is enabled via Cargo feature unification.
static DID_PAUSE_CLOCK: AtomicBool = AtomicBool::new(false);

pub(crate) fn did_pause_clock() -> bool {
    DID_PAUSE_CLOCK.load(Ordering::Acquire)
}

#[derive(Debug, Clone, Copy)]
struct PausedInner {
    base: std::time::Instant,
    unfrozen: Option<std::time::Instant>,
}

#[derive(Debug, Clone)]
pub(crate) struct PausedClock {
    inner: Rc<Cell<PausedInner>>,
}

impl PausedClock {
    /// Creates a paused clock anchored at the current real monotonic instant.
    pub(crate) fn new() -> Self {
        DID_PAUSE_CLOCK.store(true, Ordering::Release);
        Self {
            inner: Rc::new(Cell::new(PausedInner {
                base: std::time::Instant::now(),
                unfrozen: None,
            })),
        }
    }

    pub(crate) fn now(&self) -> Instant {
        let state = self.inner.get();
        let mut t = state.base;
        if let Some(unfrozen) = state.unfrozen {
            t += unfrozen.elapsed();
        }
        Instant::from_std(t)
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.inner.get().unfrozen.is_none()
    }

    #[track_caller]
    pub(crate) fn pause(&self) {
        DID_PAUSE_CLOCK.store(true, Ordering::Release);
        let mut state = self.inner.get();
        let unfrozen = state.unfrozen.take().expect("clock is already paused");
        state.base += unfrozen.elapsed();
        self.inner.set(state);
    }

    #[track_caller]
    pub(crate) fn resume(&self) {
        let mut state = self.inner.get();
        assert!(state.unfrozen.is_none(), "clock is not paused");
        state.unfrozen = Some(std::time::Instant::now());
        self.inner.set(state);
    }

    #[track_caller]
    pub(crate) fn advance(&self, duration: Duration) {
        let mut state = self.inner.get();
        assert!(state.unfrozen.is_none(), "cannot advance an unfrozen clock");
        state.base += duration;
        self.inner.set(state);
    }

    #[track_caller]
    pub(crate) fn advance_to(&self, target: Instant) {
        let target = target.into_std();
        let mut state = self.inner.get();
        assert!(state.unfrozen.is_none(), "cannot advance an unfrozen clock");
        if target > state.base {
            state.base = target;
            self.inner.set(state);
        }
    }
}

/// Pauses time on the current runtime.
///
/// The current value of [`Instant::now`] is saved and all subsequent calls to
/// [`Instant::now`] will return the saved value until [`advance`] is called,
/// [`resume`] is called, or time auto-advances when the runtime has no other
/// work to do.
///
/// # Panics
///
/// Panics if called outside a [`Runtime`], if time is already paused, or if
/// the runtime was configured with a custom [`Clock`](super::Clock).
#[track_caller]
pub fn pause() {
    Runtime::with_current(|rt| rt.pause_clock());
}

/// Resumes time on the current runtime.
///
/// Real-time progression resumes from the current virtual instant rather than
/// resetting to wall-clock time.
///
/// # Panics
///
/// Panics if called outside a [`Runtime`] or if time is not currently paused.
#[track_caller]
pub fn resume() {
    Runtime::with_current(|rt| rt.resume_clock());
}

/// Advances the current runtime's paused clock by `duration`, wakes any timers
/// whose deadlines have been reached, and yields so woken tasks can run.
///
/// # Panics
///
/// Panics if called outside a [`Runtime`] or if time is not currently paused.
pub async fn advance(duration: Duration) {
    Runtime::with_current(|rt| rt.assert_paused_clock());
    yield_now().await;
    Runtime::with_current(|rt| {
        rt.advance_paused_clock(duration);
        rt.wake_timers();
    });
    yield_now().await;
}

async fn yield_now() {
    let mut yielded = false;
    std::future::poll_fn(|cx| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await;
}
