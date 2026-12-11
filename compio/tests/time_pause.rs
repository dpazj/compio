// Adapted from Tokio's time test suite (MIT License).
#![cfg(not(miri))]

mod time_support;

use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use compio::time::{self, Instant, Sleep};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use time_support::{assert_elapsed, assert_pending, assert_ready};

#[compio::test]
async fn pause_time_in_main() {
    time::pause();
}

#[compio::test]
async fn pause_time_in_task() {
    let t = compio::runtime::spawn(async {
        time::pause();
    });

    t.await.unwrap();
}

#[test]
fn paused_time_is_deterministic() {
    let run_1 = paused_time_stress_run();
    let run_2 = paused_time_stress_run();

    assert_eq!(run_1, run_2);
}

#[compio::main(start_paused = true)]
async fn paused_time_stress_run() -> Vec<Duration> {
    let mut rng = StdRng::seed_from_u64(1);

    let mut times = vec![];
    let start = Instant::now();
    for _ in 0..10_000 {
        let sleep = rng.random_range(Duration::from_secs(0)..Duration::from_secs(1));
        time::sleep(sleep).await;
        times.push(start.elapsed());
    }

    times
}

#[compio::test(start_paused = true)]
async fn advance_after_poll() {
    time::sleep(ms(1)).await;

    let start = Instant::now();

    let mut sleep = time_support::spawn(time::sleep_until(start + ms(300)));

    assert_pending!(sleep.poll());

    let before = Instant::now();
    time::advance(ms(100)).await;
    assert_elapsed!(before, ms(100));

    assert_pending!(sleep.poll());
}

#[compio::test(start_paused = true)]
async fn sleep_no_poll() {
    let start = Instant::now();

    time::advance(ms(1)).await;

    let mut sleep = time_support::spawn(time::sleep_until(start + ms(300)));

    let before = Instant::now();
    time::advance(ms(100)).await;
    assert_elapsed!(before, ms(100));

    assert_pending!(sleep.poll());
}

enum State {
    Begin,
    AwaitingAdvance(Pin<Box<dyn Future<Output = ()>>>),
    AfterAdvance,
}

struct Tester {
    sleep: Pin<Box<Sleep>>,
    state: State,
    before: Option<Instant>,
    poll: bool,
}

impl Future for Tester {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match &mut self.state {
            State::Begin => {
                if self.poll {
                    assert_pending!(self.sleep.as_mut().poll(cx));
                }
                self.before = Some(Instant::now());
                let advance_fut = Box::pin(time::advance(ms(100)));
                self.state = State::AwaitingAdvance(advance_fut);
                self.poll(cx)
            }
            State::AwaitingAdvance(advance_fut) => match advance_fut.as_mut().poll(cx) {
                Poll::Pending => Poll::Pending,
                Poll::Ready(()) => {
                    self.state = State::AfterAdvance;
                    self.poll(cx)
                }
            },
            State::AfterAdvance => {
                assert_elapsed!(self.before.unwrap(), ms(100));

                assert_pending!(self.sleep.as_mut().poll(cx));

                Poll::Ready(())
            }
        }
    }
}

#[compio::test(start_paused = true)]
async fn sleep_same_task() {
    let start = Instant::now();

    time::advance(ms(1)).await;

    let sleep = Box::pin(time::sleep_until(start + ms(300)));

    Tester {
        sleep,
        state: State::Begin,
        before: None,
        poll: true,
    }
    .await;
}

#[compio::test(start_paused = true)]
async fn sleep_same_task_no_poll() {
    let start = Instant::now();

    time::advance(ms(1)).await;

    let sleep = Box::pin(time::sleep_until(start + ms(300)));

    Tester {
        sleep,
        state: State::Begin,
        before: None,
        poll: false,
    }
    .await;
}

#[compio::test(start_paused = true)]
async fn test_time_advance_sub_ms() {
    let now = Instant::now();

    let dur = Duration::from_micros(51_592);
    time::advance(dur).await;

    assert_eq!(now.elapsed(), dur);

    let now = Instant::now();
    let dur = Duration::from_micros(1);
    time::advance(dur).await;

    assert_eq!(now.elapsed(), dur);
}

#[compio::test(start_paused = true)]
async fn test_time_advance_3ms_and_change() {
    let now = Instant::now();

    let dur = Duration::from_micros(3_141_592);
    time::advance(dur).await;

    assert_eq!(now.elapsed(), dur);

    let now = Instant::now();
    let dur = Duration::from_micros(3_123_456);
    time::advance(dur).await;

    assert_eq!(now.elapsed(), dur);
}

#[compio::test(start_paused = true)]
async fn submillis_advance_with_pending_sleep() {
    let start = Instant::now();

    time::advance(Duration::from_millis(1)).await;

    let mut sleep = time_support::spawn(time::sleep_until(start + Duration::from_secs(60)));

    assert_pending!(sleep.poll());

    let before = Instant::now();
    let dur = Duration::from_micros(51_592);
    time::advance(dur).await;
    assert_eq!(before.elapsed(), dur);

    assert_pending!(sleep.poll());
}

#[compio::test(start_paused = true)]
async fn exact_1ms_advance() {
    let now = Instant::now();

    let dur = Duration::from_millis(1);
    time::advance(dur).await;

    assert_eq!(now.elapsed(), dur);

    let now = Instant::now();
    let dur = Duration::from_millis(1);
    time::advance(dur).await;

    assert_eq!(now.elapsed(), dur);
}

#[compio::test(start_paused = true)]
async fn advance_once_with_timer() {
    let mut sleep = time_support::spawn(time::sleep(Duration::from_millis(1)));
    assert_pending!(sleep.poll());

    time::advance(Duration::from_micros(250)).await;
    assert_pending!(sleep.poll());

    time::advance(Duration::from_micros(1500)).await;

    assert!(sleep.is_woken());
    assert_ready!(sleep.poll());
}

#[compio::test(start_paused = true)]
async fn advance_multi_with_timer() {
    let mut sleep = time_support::spawn(time::sleep(Duration::from_millis(1)));
    assert_pending!(sleep.poll());

    time::advance(Duration::from_micros(250)).await;
    assert_pending!(sleep.poll());

    time::advance(Duration::from_micros(250)).await;
    assert_pending!(sleep.poll());

    time::advance(Duration::from_micros(250)).await;
    assert_pending!(sleep.poll());

    time::advance(Duration::from_micros(250)).await;
    assert!(sleep.is_woken());
    assert_ready!(sleep.poll());
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[cfg(unix)]
#[compio::test(start_paused = true)]
async fn paused_time_join_unix_datagram_and_sleep() {
    use compio::{
        io::{AsyncRead, AsyncWriteExt},
        net::UnixStream,
    };

    let time = Instant::now();
    let (s1, s2) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut sock1 = UnixStream::from_std(s1).unwrap();
    let mut sock2 = UnixStream::from_std(s2).unwrap();

    futures_util::join!(
        async {
            sock1.write_all([1u8]).await.0.unwrap();
            time::sleep(Duration::from_millis(100)).await;
        },
        async {
            let (n, buf) = sock2.read([0u8; 1]).await.unwrap();
            assert_eq!(n, 1);
            assert_eq!(buf, [1u8]);
            assert_eq!(time.elapsed(), Duration::ZERO);
        },
    );
}

#[cfg(unix)]
#[compio::test(start_paused = true)]
async fn paused_time_spawn_unix_datagram_and_sleep() {
    use compio::{
        io::{AsyncRead, AsyncWriteExt},
        net::UnixStream,
    };

    let time = Instant::now();
    let (s1, s2) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut sock1 = UnixStream::from_std(s1).unwrap();
    let mut sock2 = UnixStream::from_std(s2).unwrap();

    sock1.write_all([1u8]).await.0.unwrap();

    let h = compio::runtime::spawn(async move {
        let (n, buf) = sock2.read([0u8; 1]).await.unwrap();
        assert_eq!(n, 1);
        assert_eq!(buf, [1u8]);
        assert_eq!(time.elapsed(), Duration::ZERO);
    });

    time::sleep(Duration::from_millis(100)).await;
    h.await.unwrap();
    assert_eq!(time.elapsed(), Duration::from_millis(100));
}

#[compio::test(start_paused = true)]
async fn interval_with_paused_time() {
    let start = Instant::now();
    let mut interval = time::interval_at(start, ms(300));

    assert_eq!(interval.tick().await, start);
    assert_eq!(start.elapsed(), Duration::ZERO);

    assert_eq!(interval.tick().await, start + ms(300));
    assert_eq!(start.elapsed(), ms(300));

    time::advance(ms(100)).await;
    assert_eq!(start.elapsed(), ms(400));

    assert_eq!(interval.tick().await, start + ms(600));
    assert_eq!(start.elapsed(), ms(600));
}

#[compio::test(start_paused = true)]
async fn spawn_blocking_inhibits_auto_advance() {
    let start = Instant::now();

    let (res, ()) = futures_util::join!(
        async {
            let val = compio::runtime::spawn_blocking(|| {
                std::thread::sleep(Duration::from_millis(20));
                42
            })
            .await
            .unwrap();
            assert_eq!(start.elapsed(), Duration::ZERO);
            val
        },
        async {
            time::sleep(Duration::from_millis(100)).await;
            assert_eq!(start.elapsed(), Duration::from_millis(100));
        },
    );

    assert_eq!(res, 42);
    assert_eq!(start.elapsed(), Duration::from_millis(100));
}

#[compio::test]
async fn spawn_blocking_before_pause_inhibits_auto_advance() {
    let handle = compio::runtime::spawn_blocking(|| {
        std::thread::sleep(Duration::from_millis(20));
        99
    });

    time::pause();
    let start = Instant::now();

    let (res, ()) = futures_util::join!(
        async {
            let val = handle.await.unwrap();
            assert_eq!(start.elapsed(), Duration::ZERO);
            val
        },
        async {
            time::sleep(Duration::from_millis(100)).await;
            assert_eq!(start.elapsed(), Duration::from_millis(100));
        },
    );

    assert_eq!(res, 99);
    assert_eq!(start.elapsed(), Duration::from_millis(100));
}
