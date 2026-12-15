use super::finding::{Finding, Seed};
use crate::catalog::rules::config::PLUMB_CURRENT;
use plumb::seat::release::{Authority, Stable};
use std::process::Command;

const MARK: &str = "PLUMB_DEPOT_MARK";

pub fn mark() -> Vec<Finding> {
    let Some(raw) = std::env::var_os(MARK) else {
        return Vec::new();
    };
    let Ok(expected) = raw.into_string() else {
        return vec![Finding::new(Seed::blind(
            &PLUMB_CURRENT,
            format!("{MARK} is not valid UTF-8"),
        ))];
    };
    if !valid(&expected) {
        return vec![Finding::new(Seed::blind(
            &PLUMB_CURRENT,
            format!("{MARK} must be a 64-character lowercase hex depot mark"),
        ))];
    }
    let active = match plumb::depot::rules() {
        Ok(rules) => rules.mark(),
        Err(error) => {
            return vec![Finding::new(Seed::blind(
                &PLUMB_CURRENT,
                format!("cannot read active Plumb depot mark: {error}"),
            ))];
        }
    };
    if expected == active {
        Vec::new()
    } else {
        vec![Finding::new(Seed::wrong(
            &PLUMB_CURRENT,
            format!("pinned depot mark {expected} disagrees with active Plumb depot {active}"),
        ))]
    }
}

pub(crate) fn valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn runtime() -> Vec<Finding> {
    let Some(manager) = managed() else {
        return Vec::new();
    };
    let running = plumb::version!("PLUMB");
    let state = match std::fs::read_to_string(&manager) {
        Ok(state) => state,
        Err(error) => {
            return vec![Finding::new(Seed::blind(
                &PLUMB_CURRENT,
                format!(
                    "cannot read managed Plumb identity {}: {error}",
                    manager.display()
                ),
            ))];
        }
    };
    let field = |name: &str| {
        state
            .lines()
            .find_map(|line| line.split_once('=').filter(|(key, _)| *key == name))
            .map(|(_, value)| value.trim())
    };
    if field("channel") != Some("stable") || field("version") != Some(running) {
        return vec![Finding::new(Seed::wrong(
            &PLUMB_CURRENT,
            format!("managed Plumb identity is not stable {running}; reinstall stable latest"),
        ))];
    }
    let releases = authority();
    let latest = match latest(&releases) {
        Ok(latest) => latest,
        Err(finding) => return vec![finding],
    };
    if latest == running {
        Vec::new()
    } else {
        vec![Finding::new(Seed::wrong(
            &PLUMB_CURRENT,
            format!(
                "the running Plumb is {running}, stable latest is {latest}; reinstall stable latest",
            ),
        ))]
    }
}

pub(crate) struct Control {
    authority: Authority,
    pointer: Stable,
}

pub(crate) fn stable() -> Result<bool, String> {
    let Some(path) = managed() else {
        return Ok(false);
    };
    let state = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(state.lines().any(|line| line.trim() == "channel=stable"))
}

impl Control {
    pub(crate) fn snapshot(tool: &str, base: Option<&str>) -> Result<Self, String> {
        let authority = match base {
            Some(base) => Authority::at(&format!("{}/{tool}", base.trim_end_matches('/'))),
            None if tool == "plumb" => Authority::at(&authority()),
            None => Authority::product(tool),
        };
        let pointer = Self::read(tool, &authority)?;
        Ok(Self { authority, pointer })
    }

    fn read(tool: &str, authority: &Authority) -> Result<Stable, String> {
        let url = authority.pointer("stable");
        let bytes =
            Self::fetch(&url).map_err(|error| format!("{tool} stable at {url}: {error}"))?;
        Stable::parse(tool, &bytes)
            .map_err(|error| format!("invalid {tool} stable at {url}: {error}"))
    }

    pub(crate) fn fetch(url: &str) -> Result<Vec<u8>, String> {
        let fetch = if url.starts_with("http://127.0.0.1:") || url.starts_with("http://[::1]:") {
            plumb::bucket::fetch
        } else {
            plumb::bucket::secure
        };
        fetch(url)?.ok_or_else(|| format!("missing object at {url}"))
    }

    pub(crate) fn tool(&self) -> &str {
        self.pointer.product()
    }

    pub(crate) fn version(&self) -> &str {
        self.pointer.version()
    }

    pub(crate) fn url(&self) -> String {
        self.authority.seal("stable", self.version())
    }

    pub(crate) fn seal(&self) -> Result<Vec<u8>, String> {
        let bytes = Self::fetch(&self.url())?;
        self.pointer.verify(&bytes)?;
        Ok(bytes)
    }

    pub(crate) fn rolled(&self) -> Result<Option<String>, String> {
        let current = Self::read(self.tool(), &self.authority)?;
        let version = current.version();
        if !matched(self.version(), version) {
            return Ok(Some(format!(
                "{} {} -> {version}",
                self.tool(),
                self.version()
            )));
        }
        if current != self.pointer {
            return Err(format!(
                "{} stable identity changed at {}",
                self.tool(),
                self.authority.pointer("stable")
            ));
        }
        Ok(None)
    }
}

pub(crate) fn isolated(
    root: &std::path::Path,
    execution: Option<&plumb::config::Execution>,
) -> Option<bool> {
    let mut command = match execution {
        Some(execution) => execution.command("plumb").ok()?,
        None => Command::new(plumb::config::binary()?),
    };
    command.current_dir(root).args(["doctor", ".", "--json"]);
    let output = command.output().ok()?;
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    Some(pure(&report))
}

pub(crate) fn matched(running: &str, latest: &str) -> bool {
    running == latest
}

pub(crate) fn pure(report: &serde_json::Value) -> bool {
    let Some(findings) = report.get("findings").and_then(serde_json::Value::as_array) else {
        return false;
    };
    let mut current = false;
    for finding in findings {
        let grade = finding
            .get("grade")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if !matches!(grade, "out of true" | "blind") {
            continue;
        }
        let code = finding
            .get("code")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if code != PLUMB_CURRENT.0 {
            return false;
        }
        current = true;
    }
    current
}

fn authority() -> String {
    plumb::rig::Rig::resolve(None, &plumb::rig::Rig::prefix(), &plumb::config::value)
        .map(|rig| rig.releases)
        .unwrap_or_else(|_| "https://releases.plumb.perish.uk".to_string())
}

fn latest(releases: &str) -> Result<String, Finding> {
    let url = plumb::seat::release::Authority::at(releases).pointer("stable");
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
        ])
        .arg(&url)
        .output();
    let output = match output {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return Err(Finding::new(Seed::blind(
                &PLUMB_CURRENT,
                format!(
                    "cannot read Plumb stable latest at {url}: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            )));
        }
        Err(error) => {
            return Err(Finding::new(Seed::blind(
                &PLUMB_CURRENT,
                format!("cannot read Plumb stable latest at {url}: {error}"),
            )));
        }
    };
    let pointer: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        Finding::new(Seed::blind(
            &PLUMB_CURRENT,
            format!("cannot parse Plumb stable latest at {url}: {error}"),
        ))
    })?;
    let version = pointer
        .get("releaseVersion")
        .and_then(serde_json::Value::as_str);
    let valid = pointer.get("schema").and_then(serde_json::Value::as_u64) == Some(1)
        && pointer.get("product").and_then(serde_json::Value::as_str) == Some("plumb")
        && pointer.get("channel").and_then(serde_json::Value::as_str) == Some("stable");
    match version {
        Some(version) if valid => Ok(version.to_string()),
        _ => Err(Finding::new(Seed::blind(
            &PLUMB_CURRENT,
            format!("Plumb stable latest at {url} has an unknown shape"),
        ))),
    }
}

fn managed() -> Option<std::path::PathBuf> {
    let executable = plumb::config::binary()?;
    let marker = executable.parent()?.join(".plumb-manager");
    marker.is_file().then_some(marker)
}

#[cfg(test)]
mod tests {
    use super::{matched, pure};
    use serde_json::json;

    #[test]
    fn rollover() {
        assert!(matched("v0.166.0", "v0.166.0"));
        assert!(!matched("v0.166.0", "v0.167.0"));

        let solely = json!({
            "findings": [
                {"code": "config.plumb-current-and-guarded", "grade": "out of true"},
                {"code": "deps.pin", "grade": "noted"}
            ]
        });
        assert!(pure(&solely));

        let mixed = json!({
            "findings": [
                {"code": "config.plumb-current-and-guarded", "grade": "out of true"},
                {"code": "structure.layout", "grade": "out of true"}
            ]
        });
        assert!(!pure(&mixed));

        let real = json!({
            "findings": [
                {"code": "structure.layout", "grade": "out of true"}
            ]
        });
        assert!(!pure(&real));
        assert!(!pure(&json!({"findings": []})));
    }
}
