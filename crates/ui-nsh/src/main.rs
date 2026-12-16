//! Runs the Unifs graphical client directly on the machine's native backend.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> impl std::process::Termination {
    ui_nsh::logging::init();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<ui_nsh::App>()),
        platform::AppOptions {
            title: "unifs".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: "com.unifs.ui-nsh".to_owned(),
            size: (900, 700),
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!(
    "Run this binary on macOS, Windows or Linux; use the TSX entry with nsh run for iOS and Android."
);
