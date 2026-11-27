#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use unifs_provider_api::{AuthHost, CancelFlag, Error as ProviderError};
use unifs_provider_gdrive::GDriveConfig;
use unifs_support::test_util::SteppedClock;
use unifs_support::{Clock, Error as SupportError, Rng};
use unifs_types::Timestamp;

#[derive(Clone)]
pub struct TestClock {
    unix_ms: Arc<AtomicI64>,
}

impl TestClock {
    pub fn new(unix_ms: i64) -> Self {
        Self { unix_ms: Arc::new(AtomicI64::new(unix_ms)) }
    }

    pub fn set(&self, unix_ms: i64) {
        self.unix_ms.store(unix_ms, Ordering::SeqCst);
    }

    pub fn advance(&self, delta_ms: i64) {
        self.unix_ms.fetch_add(delta_ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now(&self) -> Result<Timestamp, SupportError> {
        unifs_support::validate_timestamp(self.unix_ms.load(Ordering::SeqCst))
    }
}

pub fn stepped_clock() -> SteppedClock {
    SteppedClock::new(1_700_000_000_000)
}

pub fn config(server_uri: &str) -> GDriveConfig {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server_uri.to_owned();
    config.token_base_url = server_uri.to_owned();
    config.consent_base_url = server_uri.to_owned();
    config
}

pub fn config_with_consent_timeout(server_uri: &str, timeout_ms: u64) -> GDriveConfig {
    let mut config = config(server_uri);
    config.consent_timeout_ms = timeout_ms;
    config
}

pub fn fixed_rng(seed: u64) -> Box<dyn Rng + Send> {
    Box::new(unifs_support::test_util::FixedSeedRng::new(seed))
}

pub struct FailingHost {
    clock: Arc<dyn Clock>,
    cancel: CancelFlag,
}

impl FailingHost {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock, cancel: CancelFlag::new() }
    }
}

impl AuthHost for FailingHost {
    fn open_url(&self, _url: &[u8]) -> Result<(), ProviderError> {
        Err(ProviderError::authorize_browser_failed())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

pub struct RecordingHost {
    clock: Arc<dyn Clock>,
    cancel: CancelFlag,
    opened: Mutex<Vec<String>>,
    callback: Option<Callback>,
}

#[derive(Clone)]
enum Callback {
    Code(String),
    Denial,
}

impl RecordingHost {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock, cancel: CancelFlag::new(), opened: Mutex::new(Vec::new()), callback: None }
    }

    pub fn with_callback(clock: Arc<dyn Clock>, code: &str) -> Self {
        Self {
            clock,
            cancel: CancelFlag::new(),
            opened: Mutex::new(Vec::new()),
            callback: Some(Callback::Code(code.to_owned())),
        }
    }

    pub fn with_denial(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            cancel: CancelFlag::new(),
            opened: Mutex::new(Vec::new()),
            callback: Some(Callback::Denial),
        }
    }

    pub fn opened(&self) -> Vec<String> {
        self.opened.lock().expect("the recording lock is healthy").clone()
    }
}

impl AuthHost for RecordingHost {
    fn open_url(&self, url: &[u8]) -> Result<(), ProviderError> {
        let text =
            String::from_utf8(url.to_vec()).map_err(|_| ProviderError::authorize_url_invalid())?;
        self.opened.lock().expect("the recording lock is healthy").push(text.clone());
        if let Some(callback) = &self.callback {
            send_callback_from(&text, callback);
        }
        Ok(())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

fn send_callback_from(authorization_url: &str, callback: &Callback) {
    let Ok(url) = url::Url::parse(authorization_url) else {
        return;
    };
    let state =
        url.query_pairs().find(|(name, _)| name == "state").map(|(_, value)| value.into_owned());
    let redirect = url
        .query_pairs()
        .find(|(name, _)| name == "redirect_uri")
        .map(|(_, value)| value.into_owned());
    let (Some(state), Some(redirect)) = (state, redirect) else {
        return;
    };
    let query = match callback {
        Callback::Code(code) => url::form_urlencoded::Serializer::new(String::new())
            .append_pair("code", code)
            .append_pair("state", &state)
            .finish(),
        Callback::Denial => url::form_urlencoded::Serializer::new(String::new())
            .append_pair("error", "access_denied")
            .append_pair("state", &state)
            .finish(),
    };
    std::thread::spawn(move || send_callback(&redirect, &query));
}

fn send_callback(redirect_uri: &str, query: &str) {
    let Ok(url) = url::Url::parse(redirect_uri) else {
        return;
    };
    let Some(host) = url.host_str() else {
        return;
    };
    let Some(port) = url.port_or_known_default() else {
        return;
    };
    let target = format!("{}?{query}", url.path());
    let Ok(mut stream) = TcpStream::connect((host, port)) else {
        return;
    };
    let request =
        format!("GET {target} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response);
}
