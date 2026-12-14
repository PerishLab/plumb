use super::retired;
use crate::catalog::set;
use crate::shape::Dependencies;
use plumb_cli::Ecosystem;
use std::collections::BTreeMap;
use std::process::Command;

pub type Observed = Option<Result<plumb::packages::Observation, String>>;

pub fn observed(root: &std::path::Path) -> Observed {
    std::env::var_os("PLUMB_PACKAGES_OBSERVATION").map(|text| {
        text.into_string()
            .map_err(|_| "package observation is not text".to_string())
            .and_then(|text| plumb::packages::Observation::read(root, &text))
    })
}

pub fn read(dependencies: &mut Dependencies, root: &std::path::Path, observed: &Observed) {
    let mut cache = BTreeMap::new();
    let mut blind = Vec::new();
    for dependency in &mut dependencies.held {
        if retired(&dependency.name) {
            continue;
        }
        let key = (dependency.ecosystem, dependency.name.clone());
        let latest = cache
            .entry(key)
            .or_insert_with(|| match dependency.ecosystem {
                Ecosystem::Cargo => fetch(dependency.ecosystem, &dependency.name),
                Ecosystem::Npm => npm(root, &dependency.name, observed),
            });
        match latest {
            Ok(latest) => dependency.latest = Some(latest.clone()),
            Err(error) => blind.push(error.clone()),
        }
    }
    dependencies.blind.extend(blind);
}

fn npm(root: &std::path::Path, name: &str, observed: &Observed) -> Result<String, String> {
    match observed {
        Some(Ok(held)) => held
            .latest(name)
            .map(str::to_string)
            .ok_or_else(|| format!("npm observation has no answer for {name}")),
        Some(Err(error)) => Err(error.clone()),
        None => plumb::packages::latest(root, name)
            .map_err(|error| diagnose(Ecosystem::Npm, name, error)),
    }
}

fn fetch(ecosystem: Ecosystem, name: &str) -> Result<String, String> {
    let url = match ecosystem {
        Ecosystem::Npm => return Err("npm observation must use packages".into()),
        Ecosystem::Cargo => format!(
            "{}/{}",
            set::CARGO
                .index
                .trim_start_matches("sparse+")
                .trim_end_matches('/'),
            plumb_cli::route(name)
        ),
    };
    let output = probe(&url)
        .output()
        .map_err(|error| format!("cannot read {} stable {name}: {error}", ecosystem.name()))?;
    if !output.status.success() {
        let error = format!(
            "cannot read {} stable {name}: {}",
            ecosystem.name(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
        return Err(diagnose(ecosystem, name, error));
    }
    plumb_cli::cargo(&output.stdout)
        .map_err(|error| format!("cannot read {} stable {name}: {error}", ecosystem.name()))
}

fn probe(url: &str) -> Command {
    let mut command = Command::new("curl");
    command
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--compressed",
            "--retry",
            "2",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
        ])
        .arg(url);
    command
}

fn diagnose(ecosystem: Ecosystem, name: &str, error: String) -> String {
    let Some(status) = unauthorized(&error) else {
        return error;
    };
    match ecosystem {
        Ecosystem::Npm => format!(
            "unauthenticated private npm registry (HTTP {status}) while querying {name}: missing local package-registry read credentials (not a repository manifest defect); configure NPM_CONFIG_USERCONFIG or run under a runseal read profile"
        ),
        Ecosystem::Cargo => format!(
            "unauthenticated private cargo registry (HTTP {status}) while querying {name}: missing local package-registry read credentials (not a repository manifest defect); configure registry credentials or run under a runseal read profile"
        ),
    }
}

fn unauthorized(text: &str) -> Option<u16> {
    let lower = text.to_ascii_lowercase();
    for (code, label) in [(401, "unauthorized"), (403, "forbidden")] {
        let markers = [
            format!("err_pnpm_fetch_{code}"),
            format!("returned error: {code}"),
            format!("http {code}"),
            format!("http/1.1 {code}"),
            format!("http/2 {code}"),
            format!("status {code}"),
            format!("status code {code}"),
            format!("{code} {label}"),
            format!("{label} - {code}"),
            format!("{label} ({code})"),
        ];
        if markers.iter().any(|marker| lower.contains(marker))
            || isolated(&lower, &format!("e{code}"))
        {
            return Some(code);
        }
    }
    None
}

fn isolated(text: &str, token: &str) -> bool {
    text.match_indices(token).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + token.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::{Ecosystem, diagnose, unauthorized};

    #[test]
    fn compressed() {
        let command = super::probe("https://cargo.perish.uk/pl/um/plumb");
        assert!(command.get_args().any(|arg| arg == "--compressed"));
    }

    #[test]
    fn diagnostic() {
        assert_eq!(
            unauthorized("ERR_PNPM_FETCH_401 GET https://npm.pkg.github.com/@perishlab%2fdesign"),
            Some(401)
        );
        assert_eq!(unauthorized(r#"{"error":{"code":"E403"}}"#), Some(403));
        assert_eq!(
            unauthorized("curl: (22) The requested URL returned error: 401"),
            Some(401)
        );
        assert_eq!(unauthorized("HTTP 500 internal server error"), None);
        let message = diagnose(
            Ecosystem::Npm,
            "@perishlab/design",
            "ERR_PNPM_FETCH_401 Unauthorized".into(),
        );
        assert!(message.contains("HTTP 401"), "{message}");
        assert!(message.contains("NPM_CONFIG_USERCONFIG"), "{message}");
        assert!(message.contains("runseal"), "{message}");
        assert!(
            message.contains("not a repository manifest defect"),
            "{message}"
        );
    }
}
