// Adapted from Tokio's time test suite (MIT License).
mod time_support;

use std::time::Duration;

use compio::time::{self, Instant, timeout, timeout_at};
use futures_channel::oneshot;
use futures_util::future::pending;
use time_support::{assert_pending, assert_ready_err, assert_ready_ok};

#[compio::test]
async fn simultaneous_deadline_future_completion() {
    let mut fut = time_support::spawn(timeout_at(Instant::now(), async {}));

    assert_ready_ok!(fut.poll());
}

#[cfg_attr(target_os = "wasi", ignore = "FIXME: `fut.poll()` panics on Wasi")]
#[compio::test]
async fn completed_future_past_deadline() {
    let mut fut = time_support::spawn(timeout_at(Instant::now() - ms(1000), async {}));

    assert_ready_ok!(fut.poll());
}

#[compio::test]
async fn future_and_deadline_in_future() {
    time::pause();

    let (tx, rx) = oneshot::channel();

    let mut fut = time_support::spawn(timeout_at(Instant::now() + ms(100), rx));

    assert_pending!(fut.poll());

    time::advance(ms(90)).await;

    assert_pending!(fut.poll());

    tx.send(()).unwrap();
    assert!(fut.is_woken());

    assert_ready_ok!(fut.poll()).unwrap();
}

#[compio::test]
async fn future_and_timeout_in_future() {
    time::pause();

    let (tx, rx) = oneshot::channel();

    let mut fut = time_support::spawn(timeout(ms(100), rx));

    assert_pending!(fut.poll());

    time::advance(ms(90)).await;

    assert_pending!(fut.poll());

    tx.send(()).unwrap();

    assert_ready_ok!(fut.poll()).unwrap();
}

#[compio::test]
async fn very_large_timeout() {
    time::pause();

    let (tx, rx) = oneshot::channel();

    let duration_max = Duration::from_secs(u64::MAX) + Duration::from_nanos(999_999_999);

    let mut fut = time_support::spawn(timeout(duration_max, rx));

    assert_pending!(fut.poll());

    time::advance(Duration::from_secs(86400 * 365 * 10)).await;

    assert_pending!(fut.poll());

    tx.send(()).unwrap();

    assert_ready_ok!(fut.poll()).unwrap();
}

#[compio::test]
async fn deadline_now_elapses() {
    time::pause();

    let mut fut = time_support::spawn(timeout_at(Instant::now(), pending::<()>()));

    time::advance(ms(1)).await;

    assert_ready_err!(fut.poll());
}

#[compio::test]
async fn deadline_future_elapses() {
    time::pause();

    let mut fut = time_support::spawn(timeout_at(Instant::now() + ms(300), pending::<()>()));

    assert_pending!(fut.poll());

    time::advance(ms(301)).await;

    assert!(fut.is_woken());
    assert_ready_err!(fut.poll());
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
