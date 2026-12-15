#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::process::ExitCode;

use clap::Parser;

mod backend;
mod cli;
mod commands;
mod completions;

pub(crate) use cli::{Cli, Commands};

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => err.exit(),
    };

    if let Some(Commands::Completions { shell }) = &cli.command {
        completions::generate(shell);
        return ExitCode::from(0);
    }

    if cli.command.is_none() {
        eprintln!("unifs: no subcommand provided. Run 'unifs-cli --help' for usage.");
        return ExitCode::from(2);
    }

    match commands::run_cli(cli) {
        Ok(()) => ExitCode::from(0),
        Err(error) => {
            eprintln!("unifs: {error}");
            ExitCode::from(1)
        }
    }
}
