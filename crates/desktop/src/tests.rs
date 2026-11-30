use std::time::{Duration, Instant};

use super::*;

fn temp_base() -> PathBuf {
    let base = std::env::temp_dir().join(format!("unifs-desktop-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).expect("base");
    base
}

struct StableIdentityFactory {
    inner: Arc<provider_local::MockFactory>,
    stable: std::sync::Mutex<Option<(provider_api::DisplayIdentifier, provider_api::Credentials)>>,
}

impl StableIdentityFactory {
    fn new(inner: Arc<provider_local::MockFactory>) -> Self {
        Self { inner, stable: std::sync::Mutex::new(None) }
    }
}

impl provider_api::ProviderFactory for StableIdentityFactory {
    fn identify(&self) -> types::ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(
        &'a self,
        host: &'a dyn provider_api::AuthHost,
    ) -> provider_api::ProviderFuture<'a, provider_api::ConnectedAccount> {
        use provider_api::ConnectedAccount;

        Box::pin(async move {
            if let Some((display_identifier, credentials)) =
                self.stable.lock().expect("stable identity lock").clone()
            {
                let provider =
                    self.inner.restore_with_credential_update(credentials.bytes(), None)?;
                return Ok(ConnectedAccount { display_identifier, credentials, provider });
            }
            let connected = self.inner.authorize(host).await?;
            *self.stable.lock().expect("stable identity lock") =
                Some((connected.display_identifier.clone(), connected.credentials.clone()));
            Ok(connected)
        })
    }

    fn restore(
        &self,
        credentials: &[u8],
    ) -> Result<Box<dyn provider_api::StorageProvider>, provider_api::Error> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn provider_api::CredentialUpdate>>,
    ) -> Result<Box<dyn provider_api::StorageProvider>, provider_api::Error> {
        self.inner.restore_with_credential_update(credentials, update)
    }
}

#[test]
fn logging_initialization_is_idempotent() {
    init_logging();
    init_logging();
}

#[test]
fn the_data_directory_is_created_with_its_paths() {
    let base = temp_base();
    let paths = prepare_data_dir(&base.join("data")).expect("directory");
    assert_eq!(paths.database, base.join("data").join("unifs.sqlite"));
    assert_eq!(paths.cache, base.join("data").join("cache"));
    assert!(base.join("data").is_dir());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn a_data_directory_that_cannot_be_created_is_a_startup_failure() {
    let base = temp_base();
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"not a directory").expect("blocker");
    let error = prepare_data_dir(&blocker.join("data")).expect_err("must fail");
    assert!(error.detail.contains(&blocker.join("data").display().to_string()));
    assert!(error.detail.contains("could not be created or opened"));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn the_desktop_build_connects_a_local_account_through_the_real_core() {
    use protocol::{Command, CommandResult, RequestEvent};
    use types::ProviderId;

    let base = temp_base();
    let data = base.join("data");
    let paths = prepare_data_dir(&data).expect("directory");
    let credstore: Arc<dyn credstore::CredStore> = Arc::new(credstore::MemoryCredStore::new());
    let builder = app::UnifsAppBuilder::new()
        .with_database_path(Some(paths.database))
        .with_cache_dir(paths.cache)
        .with_credstore(credstore);
    let (builder, factory) = dev_local::install(builder, &data, 0).expect("local provider");
    let app = builder.build().expect("app");
    let handle = app.handle();
    let events = submit_connect(&handle, None);
    assert!(matches!(events.first(), Some(RequestEvent::Accepted)));
    let connected = match events.last().expect("terminal event") {
        RequestEvent::Completed(CommandResult::AccountConnected { account }) => account,
        other => panic!("unexpected terminal event: {other:?}"),
    };
    assert_eq!(connected.provider, ProviderId::Local);
    assert_eq!(factory.account_count(), 1);

    let removed =
        submit_command(&handle, Command::RemoveAccount { account_id: connected.account_id });
    assert!(matches!(
        removed.last(),
        Some(RequestEvent::Completed(CommandResult::AccountRemoved { .. }))
    ));
    drop(app);
    drop(factory);
    let _ = std::fs::remove_dir_all(base);
}

fn submit_command(
    handle: &protocol::CoreHandle,
    command: protocol::Command,
) -> Vec<protocol::RequestEvent> {
    use protocol::CommandEnvelope;

    let request_id = types::RequestId::from_uuid(uuid::Uuid::new_v4());
    let submitted = handle.submit(CommandEnvelope::new(request_id, command)).expect("submit");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut collected = Vec::new();
    loop {
        match submitted.try_next_event() {
            Ok(Some(event)) => {
                let terminal = event.is_terminal();
                collected.push(event);
                if terminal {
                    return collected;
                }
            }
            Ok(None) => {}
            Err(error) => panic!("command stream closed: {error:?}"),
        }
        if Instant::now() >= deadline {
            panic!("command did not reach a terminal event");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn submit_connect(
    handle: &protocol::CoreHandle,
    reconnect_account_id: Option<types::AccountId>,
) -> Vec<protocol::RequestEvent> {
    use protocol::Command;

    submit_command(
        handle,
        Command::ConnectAccount { provider: types::ProviderId::Local, reconnect_account_id },
    )
}

fn query_result(handle: &protocol::CoreHandle, query: protocol::Query) -> protocol::QueryResult {
    use protocol::QueryReply;

    let query_handle = handle.query(query).expect("query");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match query_handle.try_receive() {
            Ok(Some(reply)) => {
                return match reply {
                    QueryReply::Ok(result) => result,
                    QueryReply::Failed(error) => panic!("query failed: {error:?}"),
                };
            }
            Ok(None) => {}
            Err(error) => panic!("query stream closed: {error:?}"),
        }
        if Instant::now() >= deadline {
            panic!("query did not receive a reply");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn boot_surface(handle: &protocol::CoreHandle) -> ui_gpui::boot::BootSurface {
    use protocol::{Query, QueryResult};

    let session = match query_result(handle, Query::GetSessionState) {
        QueryResult::SessionState(report) => report.state,
        other => panic!("unexpected session reply: {other:?}"),
    };
    let accounts = match query_result(handle, Query::ListAccounts) {
        QueryResult::Accounts(list) => list.accounts,
        other => panic!("unexpected account reply: {other:?}"),
    };
    ui_gpui::boot::decide(Some(session), Some(&accounts))
}

#[test]
fn a_relaunched_local_connect_keeps_the_interrupted_onboarding_surface() {
    use protocol::{Command, CommandResult, RequestEvent};
    use ui_gpui::boot::BootSurface;

    let base = temp_base();
    let data = base.join("data");
    let paths = prepare_data_dir(&data).expect("directory");
    let credstore: Arc<dyn credstore::CredStore> = Arc::new(credstore::MemoryCredStore::new());
    let builder = app::UnifsAppBuilder::new()
        .with_database_path(Some(paths.database.clone()))
        .with_cache_dir(paths.cache.clone())
        .with_credstore(Arc::clone(&credstore));
    let (builder, factory) = dev_local::install(builder, &data, 0).expect("local provider");
    let stable = Arc::new(StableIdentityFactory::new(Arc::clone(&factory)));
    let builder = builder.with_provider_factory(stable as Arc<dyn provider_api::ProviderFactory>);
    let app = builder.build().expect("app");
    let handle = app.handle();

    let connected = submit_connect(&handle, None);
    let connected_account = match connected.last().expect("terminal") {
        RequestEvent::Completed(CommandResult::AccountConnected { account }) => account.clone(),
        other => panic!("unexpected terminal event: {other:?}"),
    };
    let after_connect = boot_surface(&handle);

    let duplicate = submit_connect(&handle, None);
    let duplicate_code = match duplicate.last().expect("terminal") {
        RequestEvent::Failed(error) => error.code.as_str().to_owned(),
        other => panic!("expected duplicate failure, got {other:?}"),
    };

    drop(app);
    drop(factory);
    let builder = app::UnifsAppBuilder::new()
        .with_database_path(Some(paths.database))
        .with_cache_dir(paths.cache)
        .with_credstore(credstore);
    let (builder, _relaunch_factory) =
        dev_local::install(builder, &data, 0).expect("local provider");
    let relaunched = builder.build().expect("relaunched app");
    let after_relaunch = boot_surface(&relaunched.handle());

    let actual = (after_connect, duplicate_code, after_relaunch);
    let expected = (
        BootSurface::InterruptedOnboarding,
        "app.account.exists".to_owned(),
        BootSurface::InterruptedOnboarding,
    );
    let removed = submit_command(
        &relaunched.handle(),
        Command::RemoveAccount { account_id: connected_account.account_id },
    );
    assert!(matches!(
        removed.last(),
        Some(RequestEvent::Completed(CommandResult::AccountRemoved { .. }))
    ));
    assert_eq!(
        actual, expected,
        "a connected account must be visible on boot and must block a duplicate connect"
    );
    drop(relaunched);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn a_startup_error_uses_the_catalog_and_hides_paths() {
    let failure = startup_failure(&app::AppError::MissingProvider);
    assert!(failure.detail.contains("No storage provider is configured."), "{}", failure.detail);
    assert!(failure.detail.contains("Error code: app.config.provider"), "{}", failure.detail);
    assert!(!failure.detail.contains('/'), "{}", failure.detail);
}

#[test]
fn only_a_started_ui_exits_with_success() {
    assert_eq!(exit_code(&StartupOutcome::Started), 0);
    assert_eq!(
        exit_code(&StartupOutcome::Fatal {
            code: fatal::WINDOW_CODE.to_owned(),
            kind: types::ErrorKind::Bug,
        }),
        1
    );
}
