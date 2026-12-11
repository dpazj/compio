use std::{
    collections::BTreeMap,
    task::{Context, Poll, Waker},
    time::Duration,
};

use compio_log::{debug, instrument};

#[cfg(feature = "test-util")]
use super::PausedClock;
use super::{ClockHandle, Instant};

#[derive(Debug, Default)]
pub(crate) enum RuntimeClock {
    #[default]
    Real,
    Custom(ClockHandle),
    #[cfg(feature = "test-util")]
    Paused(PausedClock),
}

impl RuntimeClock {
    pub fn now(&self) -> Instant {
        match self {
            Self::Real => Instant::from_std(std::time::Instant::now()),
            Self::Custom(clock) => Instant::from_std(clock.0.now()),
            #[cfg(feature = "test-util")]
            Self::Paused(clock) => clock.now(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TimerKey {
    deadline: Instant,
    generation: u64,
}

#[derive(Debug)]
pub(crate) struct TimerRuntime {
    generation: u64,
    wheel: BTreeMap<TimerKey, Option<Waker>>,
    clock: RuntimeClock,
}

impl TimerRuntime {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::with_clock(RuntimeClock::Real)
    }

    pub fn with_clock(clock: RuntimeClock) -> Self {
        Self {
            generation: 0,
            wheel: BTreeMap::default(),
            clock,
        }
    }

    pub fn now(&self) -> Instant {
        self.clock.now()
    }

    #[cfg(feature = "test-util")]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.wheel.first_key_value().map(|(key, _)| key.deadline)
    }

    #[cfg(feature = "test-util")]
    pub fn paused_clock(&self) -> Option<PausedClock> {
        match &self.clock {
            RuntimeClock::Paused(clock) => Some(clock.clone()),
            RuntimeClock::Real | RuntimeClock::Custom(_) => None,
        }
    }

    #[cfg(feature = "test-util")]
    #[track_caller]
    pub fn pause(&mut self) {
        match &self.clock {
            RuntimeClock::Real => {
                self.clock = RuntimeClock::Paused(PausedClock::new());
            }
            RuntimeClock::Paused(clock) => clock.pause(),
            RuntimeClock::Custom(_) => {
                panic!("cannot pause time on a runtime with a custom Clock")
            }
        }
    }

    #[cfg(feature = "test-util")]
    #[track_caller]
    pub fn resume(&self) {
        match &self.clock {
            RuntimeClock::Paused(clock) => clock.resume(),
            RuntimeClock::Real | RuntimeClock::Custom(_) => {
                panic!("cannot resume time: clock is not paused")
            }
        }
    }

    #[cfg(feature = "test-util")]
    pub fn assert_paused(&self) {
        match &self.clock {
            RuntimeClock::Paused(clock) if clock.is_paused() => {}
            _ => panic!("cannot advance time: clock is not paused"),
        }
    }

    #[cfg(feature = "test-util")]
    pub fn advance_paused(&self, duration: Duration) {
        match &self.clock {
            RuntimeClock::Paused(clock) => {
                clock.advance(duration);
            }
            RuntimeClock::Real | RuntimeClock::Custom(_) => {
                panic!("cannot advance time: clock is not paused")
            }
        }
    }

    /// Return true if the timer has completed.
    pub fn is_completed(&self, key: &TimerKey) -> bool {
        !self.wheel.contains_key(key)
    }

    /// Insert a new timer. If the deadline is in the past, return `None`.
    pub fn insert(&mut self, deadline: Instant) -> Option<TimerKey> {
        if deadline <= self.now() {
            return None;
        }
        let key = TimerKey {
            deadline,
            generation: self.generation,
        };
        self.wheel.insert(key, None);

        self.generation = self
            .generation
            .checked_add(1)
            .expect("too many timers created");

        Some(key)
    }

    /// Update the waker for a timer, returning any replaced waker so the caller
    /// can drop it after releasing the `RefCell` borrow.
    pub fn update_waker(&mut self, key: &TimerKey, waker: &Waker) -> Option<Waker> {
        // Only set the waker if the timer is not completed
        let w = self.wheel.get_mut(key)?;

        // If there's already a waker set, check for duplication
        if let Some(w) = w
            && waker.will_wake(w)
        {
            return None;
        }

        w.replace(waker.clone())
    }

    /// Cancel a timer, returning any stored waker so the caller can drop it
    /// after releasing the `RefCell` borrow.
    pub fn cancel(&mut self, key: &TimerKey) -> Option<Waker> {
        self.wheel.remove(key).flatten()
    }

    /// Get the minimum timeout duration for the next poll.
    pub fn min_timeout(&self) -> Option<Duration> {
        self.wheel.first_key_value().map(|(key, _)| {
            let now = self.now();
            key.deadline.saturating_duration_since(now)
        })
    }

    /// Extract all wakers for timer futures that have reached their deadline.
    ///
    /// Callers must drop their `RefCell` borrow before waking the returned
    /// wakers, because a waker may cancel or drop another timer.
    pub fn take_expired(&mut self) -> Vec<Waker> {
        if self.wheel.is_empty() {
            return Vec::new();
        }

        let now = self.now();
        let due = ..=TimerKey {
            deadline: now,
            generation: u64::MAX,
        };

        self.wheel
            .extract_if(due, |_, _| true)
            .filter_map(|(_, w)| w)
            .collect()
    }

    pub fn poll_timer(
        &mut self,
        cx: &mut Context<'_>,
        key: &TimerKey,
    ) -> (Poll<()>, Option<Waker>) {
        instrument!(compio_log::Level::DEBUG, "poll_timer", ?cx, ?key);
        if self.is_completed(key) {
            debug!("ready");
            (Poll::Ready(()), None)
        } else {
            debug!("pending");
            let old = self.update_waker(key, cx.waker());
            (Poll::Pending, old)
        }
    }
}
