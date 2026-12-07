use super::tree::Tree;
use crate::shape::workflow::seal::Seal;
use crate::shape::workflow::simplex::{Evidence, WORKSPACE};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub fn workspace(tree: &Tree) -> Result<bool, String> {
    let Some(text) = tree.text("simplex.toml")? else {
        return Ok(false);
    };
    let doc = text
        .parse::<toml::Table>()
        .map_err(|error| format!("simplex.toml does not parse: {error}"))?;
    if doc.get("schema").and_then(toml::Value::as_str) != Some(WORKSPACE) {
        return Err(format!(
            "simplex.toml must declare schema = \"{WORKSPACE}\""
        ));
    }
    Ok(true)
}

pub fn producer(execution: &plumb::config::Execution) -> Result<String, String> {
    let output = execution
        .output(&["simplex".into(), "--version".into()])
        .map_err(|error| format!("cannot run simplex --version: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "simplex --version failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|_| "simplex --version stdout is not UTF-8".to_string())?;
    let line = text
        .replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string();
    validate(&line)?;
    Ok(line)
}

pub fn validate(line: &str) -> Result<(), String> {
    let rest = line.strip_prefix("simplex v").ok_or_else(|| {
        format!("guard/simplex requires a stable simplex producer (simplex vX.Y.Z), got {line:?}")
    })?;
    let raw = rest.split(['@', ' ', '\t']).next().unwrap_or_default();
    let parsed = semver::Version::parse(raw).map_err(|_| {
        format!("guard/simplex requires a stable simplex producer (simplex vX.Y.Z), got {line:?}")
    })?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return Err(format!(
            "guard/simplex refuses non-stable simplex producer {line:?}"
        ));
    }
    if parsed.major == 0 && parsed.minor == 0 && parsed.patch == 0 {
        return Err(format!(
            "guard/simplex refuses unbound simplex producer {line:?}"
        ));
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct World {
    schema: &'static str,
    input: String,
    producer: String,
    seals: Vec<Seal>,
}

pub fn bind(
    tree: &Tree,
    input: String,
    execution: &plumb::config::Execution,
) -> Result<String, String> {
    let identity = producer(execution)?;
    let locks = crate::catalog::set::rules()
        .map(|rules| rules.simplex.locks.clone())
        .unwrap_or_else(|_| BTreeSet::from(["simplex.lock".to_string()]));
    let mut entries = Vec::new();
    for path in tree.paths() {
        let relevant = path == "simplex.toml"
            || path.ends_with("/simplex.toml")
            || path
                .rsplit('/')
                .next()
                .is_some_and(|name| locks.contains(name));
        if relevant {
            let body = tree.text(path)?.unwrap_or_default();
            entries.push((path.to_string(), body));
        }
    }
    let evidence = Evidence::staged(&entries, &locks)?;
    if let Some(lock) = evidence.locks.first() {
        return Err(format!("guard/simplex forbids lockfile {lock}"));
    }
    if let Some(error) = evidence.invalid.first() {
        return Err(format!("guard/simplex: {error}"));
    }
    let coords = evidence
        .external
        .into_iter()
        .map(|item| item.coordinate)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let seals = if coords.is_empty() {
        Vec::new()
    } else {
        let home = execution
            .environment
            .get("SIMPLEX_HOME")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                "guard/simplex requires SIMPLEX_HOME to verify external dependencies".to_string()
            })?;
        Seal::verify(Path::new(home), &coords)?
    };
    let world = World {
        schema: "plumb.simplex-world/v1",
        input,
        producer: identity,
        seals,
    };
    let bytes = serde_json::to_vec(&world).map_err(|error| error.to_string())?;
    Ok(plumb::depot::sha(&bytes))
}

pub struct Guard {
    root: PathBuf,
    prior: BTreeSet<String>,
}

impl Guard {
    pub fn enter(root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_path_buf(),
            prior: untracked(root)?,
        })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let Ok(current) = untracked(&self.root) else {
            return;
        };
        for path in current.difference(&self.prior) {
            let full = self.root.join(path);
            let Ok(meta) = std::fs::symlink_metadata(&full) else {
                continue;
            };
            if meta.is_dir() && !meta.file_type().is_symlink() {
                let _ = std::fs::remove_dir_all(&full);
            } else {
                let _ = std::fs::remove_file(&full);
            }
        }
    }
}

fn untracked(root: &Path) -> Result<BTreeSet<String>, String> {
    let output = plumb::config::detached("git")
        .arg("-C")
        .arg(root)
        .args([
            "status",
            "--porcelain=v1",
            "--untracked-files=normal",
            "--ignored",
            "-z",
        ])
        .output()
        .map_err(|error| format!("cannot inspect Guard untracked state: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cannot inspect Guard untracked state: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found = BTreeSet::new();
    for entry in text.split('\0').filter(|entry| entry.len() > 3) {
        let code = &entry[..2];
        if code == "??" || code == "!!" {
            found.insert(entry[3..].to_string());
        }
    }
    Ok(found)
}
