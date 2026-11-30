#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use app::UnifsAppBuilder;
use credstore::MemoryCredStore;
use protocol::{Command, CommandEnvelope, CommandHandle, CoreHandle, Query, QueryReply};
use provider_api::{
    AuthHost, ConnectedAccount, CredentialUpdate, Error as ProviderError, ProviderFactory,
    ProviderFuture, QuotaState, StorageProvider,
};
use provider_local::MockFactory;
use support::Clock;
use testkit::{build_fixed_rng, build_manual_clock};
use types::{ProviderId, RequestId};
use uuid::Uuid;

/// Returns a successful authorization, then raises the cancel flag as if the
/// user pressed Cancel in the instant between authorization and commit.
struct CancelAfterAuthorizeFactory {
    inner: Arc<MockFactory>,
    cancel_on_success: AtomicBool,
}

impl ProviderFactory for CancelAfterAuthorizeFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async move {
            let connected = self.inner.authorize(host).await?;
            if self.cancel_on_success.load(Ordering::SeqCst) {
                host.cancel_flag().set();
            }
            Ok(connected)
        })
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct Rig {
    app: app::UnifsApp,
    handle: CoreHandle,
    factory: Arc<CancelAfterAuthorizeFactory>,
}

fn rig() -> Rig {
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let inner = Arc::new(
        provider_local::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory =
        Arc::new(CancelAfterAuthorizeFactory { inner, cancel_on_success: AtomicBool::new(true) });
    let provider_factory: Arc<dyn ProviderFactory> = factory.clone();
    let app = UnifsAppBuilder::new()
        .with_config(common::test_config())
        .with_provider_factory(provider_factory)
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>)
        .with_rng(Box::new(build_fixed_rng(42)))
        .with_credstore(Arc::new(MemoryCredStore::new()))
        .with_files(Arc::new(common::MemoryFiles::new()))
        .with_browser(Arc::new(common::RecordingBrowser::new()))
        .with_bus_capacity(128, 128, 512)
        .build()
        .expect("app");
    let handle = app.handle();
    Rig { app, handle, factory }
}

async fn submit(handle: &CoreHandle, command: Command) -> Vec<protocol::RequestEvent> {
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

async fn accounts(handle: &CoreHandle) -> Vec<protocol::AccountSummary> {
    let reply = handle
        .query(Query::ListAccounts)
        .expect("query")
        .reply_receiver()
        .recv()
        .await
        .expect("reply");
    match reply {
        QueryReply::Ok(protocol::QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_cancel_that_lands_after_authorize_stores_no_account() {
    let rig = rig();
    let events = submit(
        &rig.handle,
        Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None },
    )
    .await;
    match events.last().expect("terminal") {
        protocol::RequestEvent::Failed(error) => {
            assert_eq!(error.code.as_str(), "app.operation.cancelled");
        }
        other => panic!("expected cancellation, got {other:?}"),
    }
    assert!(
        accounts(&rig.handle).await.is_empty(),
        "a cancelled connect must not store an account"
    );
    assert_eq!(rig.factory.inner.account_count(), 1, "the provider did complete authorization");
    drop(rig.app);
}
