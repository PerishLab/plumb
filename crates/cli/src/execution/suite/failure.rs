use super::{Completed, Program};
use std::fmt;
use std::process::ExitStatus;

#[derive(Clone, Debug)]
pub(super) enum Failure {
    Exit(ExitStatus),
    Worker(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exit(status) => write!(formatter, "test program failed with {status}"),
            Self::Worker(error) => formatter.write_str(error),
        }
    }
}

impl Failure {
    fn status(&self) -> String {
        if let Self::Exit(status) = self {
            if let Some(code) = status.code() {
                return format!("exit {code}");
            }
            #[cfg(unix)]
            if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(status) {
                return format!("signal {signal}");
            }
        }
        "status unavailable".into()
    }
}

fn safe(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
}

pub(super) fn check(programs: &[Program], results: &[Option<Completed>]) -> Result<(), String> {
    let mut failures = Vec::new();
    let mut omitted = 0usize;
    let mut skipped = 0usize;
    for (program, result) in programs.iter().zip(results) {
        let Some(result) = result else {
            skipped += 1;
            continue;
        };
        let Err(error) = &result.result else {
            continue;
        };
        if failures.len() == 6 || !safe(&program.name) || !safe(&program.target.name) {
            omitted += 1;
            continue;
        }
        failures.push(format!(
            "{}:{} ({})",
            program.name,
            program.target.name,
            error.status()
        ));
    }
    let mut parts = Vec::new();
    if !failures.is_empty() {
        parts.push(format!("test programs failed: {}", failures.join(", ")));
    }
    if omitted > 0 {
        parts.push(format!("failed test programs omitted: {omitted}"));
    }
    if skipped > 0 {
        parts.push(format!("test programs not started: {skipped}"));
    }
    if parts.is_empty() {
        Ok(())
    } else {
        Err(parts.join("; "))
    }
}
