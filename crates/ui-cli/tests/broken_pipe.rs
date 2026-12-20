#![allow(clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

fn spawn_completions(shell: &str) -> Child {
    Command::new(env!("CARGO_BIN_EXE_unifs-cli"))
        .args(["completions", shell])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn unifs-cli")
}

fn assert_exits_cleanly_after_stdout_closes(shell: &str) {
    let mut child = spawn_completions(shell);
    let stdout = child.stdout.take().expect("child stdout is piped");
    let mut reader = BufReader::new(stdout);
    let mut first_line = String::new();
    reader.read_line(&mut first_line).expect("failed to read a line");
    assert!(!first_line.is_empty(), "unifs-cli printed no completions for {shell}");
    drop(reader);

    let output = child.wait_with_output().expect("failed to wait for unifs-cli");
    assert!(
        output.status.success(),
        "unifs-cli completions {shell} did not exit cleanly after stdout closed: {output:?}"
    );
}

#[test]
fn completions_bash_exit_cleanly_when_stdout_closes() {
    assert_exits_cleanly_after_stdout_closes("bash");
}

#[test]
fn completions_zsh_exit_cleanly_when_stdout_closes() {
    assert_exits_cleanly_after_stdout_closes("zsh");
}

#[test]
fn completions_fish_exit_cleanly_when_stdout_closes() {
    assert_exits_cleanly_after_stdout_closes("fish");
}
