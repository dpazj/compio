// Adapted from Tokio's time test suite (MIT License).
use std::time::Duration;

use compio::time::Instant;

#[compio::test(start_paused = true)]
async fn test_start_paused() {
    let now = Instant::now();

    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(1));
        assert_eq!(now, Instant::now());
    }
}
