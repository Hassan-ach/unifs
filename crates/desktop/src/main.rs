#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

#[cfg(all(feature = "dev-local-provider", not(debug_assertions)))]
compile_error!("dev-local-provider must never be enabled in a release build");

#[cfg(any(feature = "dev-local-provider", test))]
mod dev_local;
mod ports;
mod profile;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{point, px, size, AppContext as _, Bounds, WindowBounds, WindowOptions};
use ports::{DesktopClock, DesktopDialogs, DesktopIdentifiers, DesktopMetadata};
use tracing_subscriber::EnvFilter;
use ui_gpui::{fatal, EnvironmentInfo, StartupOutcome, UiPorts};

#[derive(Debug)]
struct DataPaths {
    database: PathBuf,
    cache: PathBuf,
}

#[derive(Debug)]
struct StartupFailure {
    detail: String,
}

fn startup_failure(error: &app::AppError) -> StartupFailure {
    StartupFailure { detail: fatal::detail_for(error.code(), error.kind()) }
}

fn exit_code(outcome: &StartupOutcome) -> i32 {
    match outcome {
        StartupOutcome::Started => 0,
        StartupOutcome::Fatal { .. } => 1,
    }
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

#[cfg(any(feature = "dev-local-provider", test))]
const UI_PROVIDER: types::ProviderId = types::ProviderId::Local;
#[cfg(not(any(feature = "dev-local-provider", test)))]
const UI_PROVIDER: types::ProviderId = types::ProviderId::Gdrive;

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
        if let Err(error) = gpui_kit::open_window(window_options(), cx, move |_window, cx| {
            let detail = detail.clone();
            cx.new(|_| ui_gpui::FatalSurface::new(detail))
        }) {
            tracing::error!(error = %error, "fatal window could not be created");
        }
    });
    std::process::exit(1)
}

fn main() {
    init_logging();
    let profile = profile::RuntimeProfile::current();
    let loaded = app::load_config_from(&profile.config_path());
    for warning in &loaded.warnings {
        tracing::warn!(
            path = %warning.path.display(),
            code = warning.code,
            key = warning.key.unwrap_or("-"),
            "configuration warning"
        );
    }
    let data = profile.data_dir();
    let paths = match prepare_data_dir(&data) {
        Ok(paths) => paths,
        Err(failure) => show_startup_failure(failure),
    };
    let mut builder = app::UnifsAppBuilder::new().with_config(loaded.config);
    #[cfg(feature = "dev-local-provider")]
    {
        let (installed, factory) =
            match dev_local::install(builder, &data, loaded.local_authorize_delay_ms) {
                Ok(installed) => installed,
                Err(failure) => show_startup_failure(failure),
            };
        tracing::warn!(
            accounts = factory.account_count(),
            delay_ms = loaded.local_authorize_delay_ms,
            "dev local provider is active; this build is not for release"
        );
        builder = installed;
    }
    let gdrive_configured = loaded.gdrive.is_some();
    #[cfg(not(feature = "dev-local-provider"))]
    match loaded.gdrive {
        Some(drive) => builder = builder.with_gdrive(drive),
        None => tracing::warn!(
            path = %profile.config_path().display(),
            "Google Drive is not configured; set gdrive.client_id and gdrive.client_secret"
        ),
    }
    let environment = EnvironmentInfo::new(
        profile.config_path(),
        data.clone(),
        paths.cache.clone(),
        gdrive_configured,
    );
    builder = builder.with_database_path(Some(paths.database)).with_cache_dir(paths.cache);
    let app = match builder.build() {
        Ok(app) => app,
        Err(error) => show_startup_failure(startup_failure(&error)),
    };
    let ports = UiPorts::new(
        Arc::new(DesktopIdentifiers::new()),
        Arc::new(DesktopDialogs),
        Arc::new(DesktopClock),
        UI_PROVIDER,
    )
    .with_environment(environment)
    .with_metadata(Arc::new(DesktopMetadata));
    let outcome = Arc::new(std::sync::Mutex::new(StartupOutcome::Started));
    let sink = {
        let outcome = Arc::clone(&outcome);
        move |value| match outcome.lock() {
            Ok(mut slot) => *slot = value,
            Err(error) => tracing::error!(error = %error, "startup outcome lock poisoned"),
        }
    };
    ui_gpui::run_with_outcome(app.handle(), ports, sink);
    let exit = match outcome.lock() {
        Ok(outcome) => exit_code(&outcome),
        Err(error) => {
            tracing::error!(error = %error, "startup outcome lock poisoned");
            1
        }
    };
    if exit != 0 {
        std::process::exit(exit);
    }
}

#[cfg(test)]
mod tests;
