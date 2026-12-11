// Adapted from Tokio's time test suite (MIT License).
use std::{sync::Arc, time::Duration};

use compio::{
    runtime::RuntimeBuilder,
    time::{self, Clock, Instant},
};

#[compio::test]
async fn resume_lets_time_move_forward_instead_of_resetting_it() {
    let start = Instant::now();
    time::pause();
    time::advance(Duration::from_secs(10)).await;
    let advanced_by_ten_secs = Instant::now();
    assert!(advanced_by_ten_secs - start > Duration::from_secs(10));
    assert!(advanced_by_ten_secs - start < Duration::from_secs(11));
    time::resume();
    assert!(advanced_by_ten_secs < Instant::now());
    assert!(Instant::now() - advanced_by_ten_secs < Duration::from_secs(1));
}

#[compio::test]
async fn can_pause_after_resume() {
    let start = Instant::now();
    time::pause();
    time::advance(Duration::from_secs(10)).await;
    time::resume();
    time::pause();
    time::advance(Duration::from_secs(10)).await;
    assert!(Instant::now() - start > Duration::from_secs(20));
    assert!(Instant::now() - start < Duration::from_secs(21));
}

#[compio::test]
#[should_panic]
async fn freezing_time_while_frozen_panics() {
    time::pause();
    time::pause();
}

#[compio::test]
#[should_panic]
async fn advancing_time_when_time_is_not_frozen_panics() {
    time::advance(Duration::from_secs(1)).await;
}

#[compio::test]
#[should_panic]
async fn resuming_time_when_not_frozen_panics() {
    time::pause();
    time::resume();
    time::resume();
}

#[test]
#[should_panic]
fn pause_outside_runtime_panics() {
    time::pause();
}

#[test]
#[should_panic]
fn resume_outside_runtime_panics() {
    time::resume();
}

#[test]
#[should_panic]
fn advance_outside_runtime_panics() {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Waker},
    };

    let fut = pin!(time::advance(Duration::from_secs(1)));
    let _ = fut.poll(&mut Context::from_waker(Waker::noop()));
}

#[test]
#[should_panic]
fn pause_with_custom_clock_panics() {
    struct FixedClock(std::time::Instant);

    impl Clock for FixedClock {
        fn now(&self) -> std::time::Instant {
            self.0
        }
    }

    let rt = RuntimeBuilder::new()
        .clock(Arc::new(FixedClock(std::time::Instant::now())))
        .build()
        .unwrap();
    rt.block_on(async {
        time::pause();
    });
}

#[test]
fn start_paused_builder_creates_independent_clocks() {
    let mut builder = RuntimeBuilder::new();
    builder.start_paused(true);

    let rt1 = builder.build().unwrap();
    let rt2 = builder.build().unwrap();

    let start2 = rt2.block_on(async { Instant::now() });
    rt1.block_on(async {
        time::advance(Duration::from_secs(60)).await;
    });
    let after2 = rt2.block_on(async { Instant::now() });

    assert_eq!(start2, after2);
}
