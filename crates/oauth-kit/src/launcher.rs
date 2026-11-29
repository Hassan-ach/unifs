use crate::error::Error;

pub trait BrowserLauncher {
    fn open(&mut self, url: &str) -> Result<(), Error>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultBrowserLauncher;

impl BrowserLauncher for DefaultBrowserLauncher {
    fn open(&mut self, url: &str) -> Result<(), Error> {
        open::that(url).map_err(|_| Error::browser_failed())
    }
}
