#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> impl std::process::Termination {
    ui_nsh::logging::init();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<ui_nsh::App>()),
        platform::AppOptions {
            title: "unifs".to_owned(),
            #[cfg(target_os = "linux")]
            app_id: "com.unifs.ui-nsh".to_owned(),
            size: (900, 700),
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("unifs-ui currently targets Linux and macOS.");
