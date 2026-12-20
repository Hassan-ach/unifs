use std::fmt::Arguments;
use std::io::{self, Write};

fn tolerate_broken_pipe(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

fn report_stdout_failure(error: io::Error) -> ! {
    let _ = writeln!(io::stderr(), "unifs: failed to write to stdout: {error}");
    std::process::exit(1)
}

pub(crate) fn write_line(args: Arguments<'_>) {
    let mut stdout = io::stdout().lock();
    if let Err(error) = tolerate_broken_pipe(writeln!(stdout, "{args}")) {
        report_stdout_failure(error);
    }
}

pub(crate) fn write_error_line(args: Arguments<'_>) {
    let mut stderr = io::stderr().lock();
    let _ = tolerate_broken_pipe(writeln!(stderr, "{args}"));
}

pub(crate) fn write_stdout_bytes(bytes: &[u8]) {
    let mut stdout = io::stdout().lock();
    let result = tolerate_broken_pipe(stdout.write_all(bytes).and_then(|()| stdout.flush()));
    if let Err(error) = result {
        report_stdout_failure(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_pipe_is_treated_as_success() {
        let result = tolerate_broken_pipe(Err(io::Error::from(io::ErrorKind::BrokenPipe)));
        assert!(result.is_ok());
    }

    #[test]
    fn other_errors_are_preserved() {
        let result = tolerate_broken_pipe(Err(io::Error::from(io::ErrorKind::PermissionDenied)));
        assert_eq!(result.err().map(|error| error.kind()), Some(io::ErrorKind::PermissionDenied));
    }
}
