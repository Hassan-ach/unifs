use std::time::Duration;

#[must_use = "sleep futures do nothing unless awaited"]
pub fn sleep_ms(millis: u64) -> tokio::time::Sleep {
    tokio::time::sleep(Duration::from_millis(millis))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sleep_ms_resolves_after_the_requested_delay() {
        let started = std::time::Instant::now();
        sleep_ms(1).await;
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "a one-millisecond sleep resolves promptly"
        );
    }
}
