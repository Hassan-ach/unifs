use super::*;
use std::path::PathBuf;
use std::sync::atomic::AtomicU8;

#[test]
fn a_poisoned_query_lock_is_an_error_not_empty_state() {
    let context = QueryContext::new(
        Arc::new(Mutex::new(db::Database::open_in_memory().expect("db"))),
        Arc::new(OperationRegistry::new()),
        false,
        Arc::new(AtomicU8::new(0)),
        PathBuf::new(),
        Arc::new(crate::ports::SystemFiles),
    );
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = context.session_state.lock().expect("lock");
        panic!("poison the query lock");
    }));
    assert!(poisoned.is_err());
    assert!(context.session_state.is_poisoned());
    assert_eq!(
        context.session_state().expect_err("poisoned lock must fail").code(),
        "app.database.unavailable"
    );
}
