use super::*;

impl DesktopIdentifiers {
    pub fn issued(&self) -> u64 {
        self.issued.load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[test]
fn identifiers_are_distinct_and_counted() {
    let source = DesktopIdentifiers::new();
    let first = source.next_request_id().expect("id");
    let second = source.next_request_id().expect("id");
    assert_ne!(first, second);
    assert_eq!(source.issued(), 2);
}

#[test]
fn the_desktop_clock_reads_the_system_time() {
    let now = DesktopClock.now().expect("time");
    assert!(now.unix_ms > 0);
}
