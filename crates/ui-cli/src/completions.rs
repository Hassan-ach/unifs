use clap::CommandFactory;
use clap_complete::{generate as clap_generate, Shell};

use crate::output;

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
    let mut script = Vec::new();
    clap_generate(shell, &mut crate::Cli::command(), "unifs-cli", &mut script);
    output::write_stdout_bytes(&script);
}
