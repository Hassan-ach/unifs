#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod ports;

use std::path::PathBuf;
use std::sync::Arc;

use ports::{DesktopClock, DesktopDialogs, DesktopIdentifiers};
use unifs_ui_gpui::UiPorts;

fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("Unifs");
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Unifs");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Unifs");
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("unifs");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local/share/unifs");
        }
    }
    std::env::temp_dir().join("unifs")
}

fn main() {
    let loaded = unifs_app::load_config();
    for warning in &loaded.warnings {
        eprintln!("unifs: {}", warning.message());
    }
    let mut builder = unifs_app::UnifsAppBuilder::new().with_config(loaded.config);
    match loaded.gdrive {
        Some(drive) => builder = builder.with_gdrive(drive),
        None => eprintln!(
            "unifs: Google Drive is not configured; set gdrive.client_id and gdrive.client_secret in {}",
            unifs_app::config_path().display()
        ),
    }
    let data = data_dir();
    match std::fs::create_dir_all(&data) {
        Ok(()) => {
            builder = builder
                .with_database_path(Some(data.join("unifs.sqlite")))
                .with_cache_dir(data.join("cache"));
        }
        Err(error) => {
            eprintln!("unifs: the data directory could not be created: {error}");
        }
    }
    let app = match builder.build() {
        Ok(app) => app,
        Err(error) => {
            eprintln!("unifs: the core could not start: {}", error.code());
            std::process::exit(1);
        }
    };
    let ports = UiPorts::new(
        Arc::new(DesktopIdentifiers::new()),
        Arc::new(DesktopDialogs),
        Arc::new(DesktopClock),
    );
    unifs_ui_gpui::run(app.handle(), ports);
}
