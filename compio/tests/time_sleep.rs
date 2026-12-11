// Adapted from Tokio's time test suite (MIT License).
#![cfg(not(miri))]

mod time_support;

use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Wake, Waker},
    time::Duration,
};

use compio::time::{self, Instant, Sleep};
use futures_util::{FutureExt, poll, select_biased, task::noop_waker_ref};
use time_support::{assert_elapsed, assert_pending};

#[compio::test(start_paused = true)]
async fn immediate_sleep() {
    let now = Instant::now();

    let sleep = time::sleep_until(now);

    sleep.await;
    assert_elapsed!(now, ms(0));
}

#[compio::test]
async fn delayed_sleep() {
    time::pause();

    for &i in &[1, 10, 60] {
        let now = Instant::now();
        let dur = ms(i);

        time::sleep_until(now + dur).await;

        assert_elapsed!(now, dur);
    }
}

#[compio::test]
async fn sub_ms_delayed_sleep() {
    time::pause();

    for _ in 0..5 {
        let now = Instant::now();
        let deadline = now + ms(1) + Duration::new(0, 1);

        time::sleep_until(deadline).await;

        assert_elapsed!(now, ms(1));
    }
}

#[compio::test]
async fn delayed_sleep_after_advance() {
    time::pause();

    time::sleep(ms(5)).await;

    let now = Instant::now();
    time::sleep_until(now + ms(60)).await;

    assert_elapsed!(now, ms(60));
}

#[cfg(not(target_os = "wasi"))]
#[test]
#[should_panic]
fn creating_sleep_outside_of_context() {
    let now = Instant::now();

    let _fut = time::sleep_until(now + ms(500));
}

#[compio::test]
async fn greater_than_max() {
    const YR_5: u64 = 5 * 365 * 24 * 60 * 60 * 1000;

    time::pause();
    time::sleep_until(Instant::now() + ms(YR_5)).await;
}

#[compio::test]
async fn short_sleeps() {
    for _ in 0..1000 {
        time::sleep(Duration::from_millis(0)).await;
    }
}

#[compio::test]
async fn multi_long_sleeps() {
    time::pause();

    for _ in 0..5u32 {
        time::sleep(Duration::from_secs(365 * 24 * 3600)).await;
    }

    let deadline = Instant::now() + Duration::from_secs(10 * 365 * 24 * 3600);

    time::sleep_until(deadline).await;

    assert!(Instant::now() >= deadline);
}

#[compio::test]
async fn long_sleeps() {
    time::pause();

    let deadline = Instant::now() + Duration::from_secs(10 * 365 * 24 * 3600);

    time::sleep_until(deadline).await;

    assert!(Instant::now() >= deadline);
    assert!(Instant::now() <= deadline + Duration::from_millis(1));
}

#[compio::test]
async fn exactly_max() {
    time::pause();
    time::sleep(Duration::MAX).await;
}

#[compio::test]
async fn sleep_after_far_future_sleep() {
    time::pause();

    let big = Duration::from_secs(u64::MAX / 10);
    select_biased! {
        _ = time::sleep(big).fuse() => {}
        _ = time::sleep(Duration::from_nanos(1)).fuse() => {}
    }
}

#[compio::test]
async fn no_out_of_bounds_close_to_max() {
    time::pause();
    time::sleep(Duration::MAX - Duration::from_millis(1)).await;
}

#[compio::test(start_paused = true)]
async fn long_wait_sleep_does_not_break_other_timers() {
    compio::runtime::spawn(time::sleep(ms(10 << 36))).detach();

    time::advance(ms((1 << 30) - 1)).await;

    let start = Instant::now();
    time::sleep(ms(10)).await;
    assert_elapsed!(start, ms(10));
}

#[compio::test(start_paused = true)]
async fn long_wait_sleep_does_not_corrupt_timers() {
    compio::runtime::spawn(time::sleep(ms(10 << 36))).detach();

    time::advance(ms((1 << 30) - 1)).await;

    let mut first = Box::pin(time::sleep(ms(10)));
    assert_pending!(poll!(first.as_mut()));
    let mut second = Box::pin(time::sleep(ms(20)));
    assert_pending!(poll!(second.as_mut()));

    time::advance(ms(30)).await;

    drop(first);

    time::advance(ms(1 << 31)).await;

    drop(second);
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[compio::test]
async fn drop_from_wake() {
    // compio's Sleep is !Send, so store the timers in thread-local storage
    // accessed from the same runtime thread when the waker fires.
    thread_local! {
        static TIMERS: RefCell<Vec<Pin<Box<Sleep>>>> = const { RefCell::new(Vec::new()) };
    }

    struct DropWaker(Arc<AtomicBool>);

    impl Wake for DropWaker {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                TIMERS.with(|list| *list.borrow_mut() = Vec::new());
            }));

            if result.is_err() {
                self.0.store(true, Ordering::SeqCst);
            }
        }
    }

    let panicked = Arc::new(AtomicBool::new(false));
    let waker = Waker::from(Arc::new(DropWaker(panicked.clone())));

    time::pause();

    TIMERS.with(|list| {
        let mut list = list.borrow_mut();
        for _ in 0..100 {
            let mut timer = Box::pin(time::sleep(Duration::from_millis(10)));
            let _ = timer.as_mut().poll(&mut Context::from_waker(&waker));
            list.push(timer);
        }
    });

    time::sleep(Duration::from_millis(11)).await;

    assert!(
        !panicked.load(Ordering::SeqCst),
        "panicked when dropping timers"
    );
}

#[compio::test]
async fn drop_from_waker_drop() {
    // compio's Sleep is !Send, so hold the secondary timer in an Rc-backed
    // thread-local slot dropped when the waker drops on the runtime thread.
    thread_local! {
        static SECONDARY: RefCell<Option<Pin<Box<Sleep>>>> = const { RefCell::new(None) };
    }

    struct TimerOwner;

    #[allow(clippy::manual_noop_waker)]
    impl Wake for TimerOwner {
        fn wake(self: Arc<Self>) {}
    }

    impl Drop for TimerOwner {
        fn drop(&mut self) {
            SECONDARY.with(|slot| drop(slot.borrow_mut().take()));
        }
    }

    let mut secondary = Box::pin(time::sleep(Duration::from_secs(3600)));
    assert_pending!(
        secondary
            .as_mut()
            .poll(&mut Context::from_waker(noop_waker_ref()))
    );

    SECONDARY.with(|slot| *slot.borrow_mut() = Some(secondary));
    let waker = Waker::from(Arc::new(TimerOwner));
    let mut primary = Box::pin(time::sleep(Duration::from_secs(3600)));
    assert_pending!(primary.as_mut().poll(&mut Context::from_waker(&waker)));

    drop(waker);
    drop(primary);
}
