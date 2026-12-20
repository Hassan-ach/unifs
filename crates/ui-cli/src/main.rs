#![cfg_attr(test, allow(clippy::expect_used, clippy::panic))]

use std::process::ExitCode;

use clap::Parser;

macro_rules! println {
    () => {
        $crate::output::write_line(format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::output::write_line(format_args!($($arg)*))
    };
}

macro_rules! eprintln {
    () => {
        $crate::output::write_error_line(format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::output::write_error_line(format_args!($($arg)*))
    };
}

mod backend;
mod cli;
mod commands;
mod completions;
mod output;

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
