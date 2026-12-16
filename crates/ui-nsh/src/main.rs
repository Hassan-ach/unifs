#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> impl std::process::Termination {
    ui_nsh::logging::init();
    platform::set_ui_sets(vec![
        ui_nsh::registry(),
        nsh_base::registry_of([nsh_base::parts::core as nsh_base::parts::Part]),
    ]);
    platform::run_app(
        platform::AppSource::Rust(rust_root()),
        platform::AppOptions {
            title: "unifs".to_owned(),
            #[cfg(target_os = "linux")]
            app_id: "com.unifs.ui-nsh".to_owned(),
            size: (900, 700),
            ..Default::default()
        },
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rust_root() -> platform::Root {
    let root = platform::Root::of::<ui_nsh::App>();
    match ui_nsh::compiled_tokens(None) {
        Ok(tokens) => root.tokens(tokens),
        Err(error) => {
            tracing::error!(error, "unifs theme failed to load");
            root
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("unifs-ui currently targets Linux and macOS.");
