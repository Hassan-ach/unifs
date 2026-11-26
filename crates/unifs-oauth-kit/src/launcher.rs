//! The browser launcher abstraction and its default implementation
//! (specs/unifs-oauth-kit.md §4.5; technical-spec.md §4.1, §6.2).

use crate::error::Error;

/// The abstraction that opens a URL in the system browser (§4.5). The URL
/// was validated by `AuthHost` under specs/unifs-provider-api.md §5.1; the
/// launcher passes it to the system browser unchanged.
pub trait BrowserLauncher {
    /// Asks the system browser to open exactly that URL (§4.5).
    ///
    /// # Errors
    ///
    /// Always `oauth.browser.failed` on failure.
    fn open(&mut self, url: &str) -> Result<(), Error>;
}

/// The default implementation (§4.5): opens the URL with the `open` crate,
/// which passes it as an argument without a shell.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultBrowserLauncher;

impl BrowserLauncher for DefaultBrowserLauncher {
    fn open(&mut self, url: &str) -> Result<(), Error> {
        open::that(url).map_err(|_| Error::browser_failed())
    }
}
