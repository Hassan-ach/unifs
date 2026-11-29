#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

#[cfg(all(feature = "dev-mock-provider", not(debug_assertions)))]
compile_error!("dev-mock-provider must never be enabled in a release build");

#[cfg(any(feature = "dev-mock-provider", test))]
mod dev_mock;
mod ports;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::label::Label;
use gpui_kit::component::v_flex;
use gpui_kit::{
    point, px, size, AppContext as _, Bounds, Context, IntoElement, ParentElement, Render, Styled,
    Window, WindowBounds, WindowOptions,
};
use ports::{DesktopClock, DesktopDialogs, DesktopIdentifiers};
use tracing_subscriber::EnvFilter;
use unifs_ui_gpui::UiPorts;

#[derive(Debug)]
struct DataPaths {
    database: PathBuf,
    cache: PathBuf,
}

#[derive(Debug)]
struct StartupFailure {
    detail: String,
}

struct StartupErrorView {
    detail: String,
}

impl Render for StartupErrorView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p_8()
            .gap_4()
            .child(Label::new("Unifs cannot start"))
            .child(Label::new(self.detail.clone()).id("startup-failure"))
            .child(
                gpui_kit::component::button::Button::new("startup-exit")
                    .label("Close")
                    .on_click(|_, _, cx| cx.quit()),
            )
    }
}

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

fn prepare_data_dir(dir: &Path) -> Result<DataPaths, StartupFailure> {
    std::fs::create_dir_all(dir).map_err(|error| StartupFailure {
        detail: format!(
            "The data directory could not be created or opened.\n{}\n{error}",
            dir.display()
        ),
    })?;
    Ok(DataPaths { database: dir.join("unifs.sqlite"), cache: dir.join("cache") })
}

fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(700.), px(360.)),
        ))),
        ..Default::default()
    }
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn show_startup_failure(failure: StartupFailure) -> ! {
    tracing::error!(detail = %failure.detail, "startup failed");
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let detail = failure.detail.clone();
        let _ = gpui_kit::open_window(window_options(), cx, move |_window, cx| {
            let detail = detail.clone();
            cx.new(|_| StartupErrorView { detail })
        });
    });
    std::process::exit(1)
}

fn main() {
    init_logging();
    let loaded = unifs_app::load_config();
    for warning in &loaded.warnings {
        tracing::warn!(
            path = %warning.path.display(),
            code = warning.code,
            key = warning.key.unwrap_or("-"),
            "configuration warning"
        );
    }
    let data = data_dir();
    let paths = match prepare_data_dir(&data) {
        Ok(paths) => paths,
        Err(failure) => show_startup_failure(failure),
    };
    let mut builder = unifs_app::UnifsAppBuilder::new().with_config(loaded.config);
    #[cfg(feature = "dev-mock-provider")]
    {
        let (installed, factory) =
            match dev_mock::install(builder, &data, loaded.mock_authorize_delay_ms) {
                Ok(installed) => installed,
                Err(failure) => show_startup_failure(failure),
            };
        tracing::warn!(
            accounts = factory.account_count(),
            delay_ms = loaded.mock_authorize_delay_ms,
            "dev mock provider is active; this build is not for release"
        );
        builder = installed;
    }
    #[cfg(not(feature = "dev-mock-provider"))]
    match loaded.gdrive {
        Some(drive) => builder = builder.with_gdrive(drive),
        None => tracing::warn!(
            path = %unifs_app::config_path().display(),
            "Google Drive is not configured; set gdrive.client_id and gdrive.client_secret"
        ),
    }
    builder = builder.with_database_path(Some(paths.database)).with_cache_dir(paths.cache);
    let app = match builder.build() {
        Ok(app) => app,
        Err(error) => show_startup_failure(StartupFailure {
            detail: format!(
                "The core could not start: {}.\nData directory: {}",
                error.code(),
                data.display()
            ),
        }),
    };
    let ports = UiPorts::new(
        Arc::new(DesktopIdentifiers::new()),
        Arc::new(DesktopDialogs),
        Arc::new(DesktopClock),
    );
    unifs_ui_gpui::run(app.handle(), ports);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base() -> PathBuf {
        let base = std::env::temp_dir().join(format!("unifs-desktop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).expect("base");
        base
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
    fn the_desktop_build_connects_a_mock_account_through_the_real_core() {
        use unifs_protocol::{Command, CommandEnvelope, CommandResult, RequestEvent};
        use unifs_types::ProviderId;

        let base = temp_base();
        let data = base.join("data");
        let paths = prepare_data_dir(&data).expect("directory");
        let builder = unifs_app::UnifsAppBuilder::new()
            .with_database_path(Some(paths.database))
            .with_cache_dir(paths.cache);
        let (builder, factory) = dev_mock::install(builder, &data, 0).expect("mock provider");
        let app = builder.build().expect("app");
        let handle = app.handle();
        let request_id = unifs_types::RequestId::from_uuid(uuid::Uuid::new_v4());
        let command = handle
            .submit(CommandEnvelope::new(
                request_id,
                Command::ConnectAccount {
                    provider: ProviderId::Gdrive,
                    reconnect_account_id: None,
                },
            ))
            .expect("submit");
        let events = command.event_receiver();
        assert!(matches!(events.recv_blocking(), Ok(RequestEvent::Accepted)));
        let terminal = events.recv_blocking().expect("terminal event");
        let connected = match terminal {
            RequestEvent::Completed(CommandResult::AccountConnected { account }) => account,
            other => panic!("unexpected terminal event: {other:?}"),
        };
        assert_eq!(connected.provider, ProviderId::Gdrive);
        assert_eq!(factory.account_count(), 1);
        drop(app);
        drop(factory);
        let _ = std::fs::remove_dir_all(base);
    }
}
