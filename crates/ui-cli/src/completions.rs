use clap::CommandFactory;
use clap_complete::{generate as clap_generate, Shell};
use std::io;

pub fn generate(shell: &str) {
    let shell = match shell {
        "bash" => Shell::Bash,
        "zsh" => Shell::Zsh,
        "fish" => Shell::Fish,
        other => {
            eprintln!("unifs: unsupported shell '{other}' (use bash, zsh, or fish)");
            std::process::exit(1);
        }
    };
    clap_generate(shell, &mut crate::Cli::command(), "unifs-cli", &mut io::stdout());
}
