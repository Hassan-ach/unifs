#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::process::ExitCode;

mod app;
mod backend;
mod state;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let core = match app::build_core_from_args(&args) {
        Ok(core) => core,
        Err(error) => {
            eprintln!("unifs: failed to start: {error}");
            return ExitCode::from(1);
        }
    };
    match app::CliApp::new(core).and_then(|app| app.run()) {
        Ok(()) => ExitCode::from(0),
        Err(error) => {
            eprintln!("unifs: terminal error: {error}");
            ExitCode::from(1)
        }
    }
}
