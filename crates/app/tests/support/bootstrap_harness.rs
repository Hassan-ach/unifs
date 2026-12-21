pub(crate) fn build_app(
    path: PathBuf,
    factory: impl Into<Option<Arc<dyn ProviderFactory>>>,
    credstore: impl Into<Arc<dyn CredStore>>,
) -> (app::UnifsApp, CoreHandle) {
    build_app_with_seed(path, factory, credstore, 42)
}

pub(crate) fn build_app_with_seed(
    path: PathBuf,
    factory: impl Into<Option<Arc<dyn ProviderFactory>>>,
    credstore: impl Into<Arc<dyn CredStore>>,
    seed: u64,
) -> (app::UnifsApp, CoreHandle) {
    let factory = factory.into();
    let credstore = credstore.into();
    let clock = Arc::new(build_manual_clock(crate::common::START_MS).expect("clock"));
    let files = Arc::new(crate::common::MemoryFiles::new());
    let browser = Arc::new(crate::common::RecordingBrowser::new());
    let mut builder = UnifsAppBuilder::in_memory()
        .with_config(crate::common::test_config())
        .with_database_path(Some(path))
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>)
        .with_rng(Box::new(build_fixed_rng(seed)))
        .with_credstore(credstore)
        .with_files(files)
        .with_browser(browser)
        .with_bus_capacity(128, 128, 512);
    if let Some(factory) = factory {
        builder = builder.with_provider_factory(factory);
    }
    let app = builder.build().expect("app");
    let handle = app.handle();
    (app, handle)
}

pub(crate) async fn submit(handle: &CoreHandle, command: Command) -> Vec<RequestEvent> {
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let handle: CommandHandle =
        handle.submit(CommandEnvelope::new(request_id, command)).expect("submit");
    let mut events = Vec::new();
    loop {
        let event = handle.event_receiver().recv().await.expect("event");
        let terminal = event.is_terminal();
        events.push(event);
        if terminal {
            return events;
        }
    }
}

pub(crate) async fn query(handle: &CoreHandle, query: Query) -> QueryReply {
    let handle: QueryHandle = handle.query(query).expect("query");
    handle.reply_receiver().recv().await.expect("query reply")
}

pub(crate) fn connect_command() -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None }
}

pub(crate) fn reconnect_command(account_id: types::AccountId) -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: Some(account_id) }
}

pub(crate) fn create_command() -> Command {
    Command::CreateVault {
        password: SecretString::new(crate::common::PASSWORD),
        encryption_default: EncryptionMode::Plain,
    }
}
