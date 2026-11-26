#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §9: no tracing events across flows, and rendered errors carry no bytes.

mod common;

use std::sync::{Arc, Mutex};

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::layer::{Context, Layer};
use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId, QuotaState,
};

/// A layer that records every event's rendered text (spec §11 item 23).
#[derive(Clone, Default)]
struct Capture {
    events: Arc<Mutex<Vec<String>>>,
}

impl<S> Layer<S> for Capture
where
    S: tracing::Subscriber,
{
    fn on_event(&self, event: &tracing::Event<'_>, _context: Context<'_, S>) {
        let mut text = String::new();
        std::fmt::Write::write_fmt(&mut text, format_args!("{event:?}")).expect("render event");
        self.events.lock().expect("capture lock").push(text);
    }
}

const PAYLOAD: &[u8] = b"topsecret123";

/// Authorizes, uploads the secret payload, downloads it back, and renders errors.
fn run_all_flows() -> Vec<String> {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    tracing::subscriber::with_default(subscriber, || {
        let factory = common::factory_with(
            common::clock(0),
            common::DEFAULT_ALIGNMENT,
            true,
            QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        );
        let host = common::TestHost::new(common::clock(0));
        let account = common::block_on(factory.authorize(&host)).expect("account");
        let provider = account.provider.as_ref();
        let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");

        let name = ObjectName::from_bytes(b"secret.bin").expect("name");
        let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
        let mut session =
            common::block_on(provider.begin_upload(&vault, &name, PAYLOAD.len() as u64, &mime))
                .expect("session");
        common::block_on(session.send_piece(0, PAYLOAD, &CancelFlag::new())).expect("send");
        let info = common::block_on(session.finish()).expect("finish");
        let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");

        let mut body = common::block_on(provider.open_download(&id, None)).expect("open");
        let bytes = common::block_on(body.read_chunk(64, &CancelFlag::new())).expect("read");
        assert_eq!(bytes, PAYLOAD, "the flow round-trips");

        // Rendered provider errors must not contain the payload either.
        let missing = ProviderObjectId::new("m999".to_owned()).expect("id");
        let stat_error = common::block_on(provider.stat(&missing)).expect_err("stat error");
        let restore_error = match factory.restore(&common::fabricated_credentials(42)) {
            Ok(_) => panic!("restore of unknown credentials should have failed"),
            Err(error) => error,
        };
        let rendered =
            format!("{}|{:?}|{}|{:?}", stat_error, stat_error, restore_error, restore_error);
        assert!(
            !rendered.contains("topsecret123"),
            "rendered errors must not contain uploaded bytes"
        );

        capture.events.lock().expect("capture lock").clone()
    })
}

#[test]
fn no_tracing_events_across_authorize_upload_and_download() {
    let events = run_all_flows();
    assert!(events.is_empty(), "the crate must emit no log events (spec §9); captured: {events:?}");
}
