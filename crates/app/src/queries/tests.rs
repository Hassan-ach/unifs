use super::*;
use std::path::PathBuf;
use std::sync::atomic::AtomicU8;

#[test]
fn a_poisoned_query_lock_is_an_error_not_empty_state() {
    let context = QueryContext::new(
        Arc::new(Mutex::new(db::Database::open_in_memory().expect("db"))),
        Arc::new(OperationRegistry::new()),
        false,
        Vec::new(),
        Arc::new(AtomicU8::new(0)),
        PathBuf::new(),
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

#[test]
fn settings_include_configuration_warnings_without_a_vault() {
    let context = QueryContext::new(
        Arc::new(Mutex::new(db::Database::open_in_memory().expect("db"))),
        Arc::new(OperationRegistry::new()),
        false,
        vec!["sync.poll_interval: support.config.out_of_range".to_owned()],
        Arc::new(AtomicU8::new(0)),
        PathBuf::new(),
        PathBuf::new(),
        Arc::new(crate::ports::SystemFiles),
    );
    match settings(&context).expect("settings") {
        QueryResult::Settings(snapshot) => assert_eq!(
            snapshot.warnings,
            vec!["sync.poll_interval: support.config.out_of_range".to_owned()]
        ),
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn a_poisoned_database_lock_reports_database_unavailable() {
    let context = QueryContext::new(
        Arc::new(Mutex::new(db::Database::open_in_memory().expect("db"))),
        Arc::new(OperationRegistry::new()),
        false,
        Vec::new(),
        Arc::new(AtomicU8::new(0)),
        PathBuf::new(),
        PathBuf::new(),
        Arc::new(crate::ports::SystemFiles),
    );
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = context.db.lock().expect("lock");
        panic!("poison the database lock");
    }));
    assert!(poisoned.is_err());
    assert!(context.db.is_poisoned());
    assert_eq!(
        context.with_db(|_db| Ok(())).expect_err("poisoned db lock must fail").code(),
        "app.database.unavailable"
    );
}
