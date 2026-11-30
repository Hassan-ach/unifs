use std::time::Duration;

#[must_use = "sleep futures do nothing unless awaited"]
pub fn sleep_ms(millis: u64) -> tokio::time::Sleep {
    tokio::time::sleep(Duration::from_millis(millis))
}

#[cfg(test)]
mod tests;
