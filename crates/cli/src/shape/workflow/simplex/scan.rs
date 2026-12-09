use super::{LEMMA, WORKSPACE};
use std::collections::BTreeSet;
use std::path::Path;

pub fn lemmas(root: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(root.join("simplex.toml"))
        .map_err(|error| format!("cannot read simplex.toml: {error}"))?;
    let doc = text
        .parse::<toml::Table>()
        .map_err(|error| format!("simplex.toml does not parse: {error}"))?;
    if doc.get("schema").and_then(toml::Value::as_str) != Some(WORKSPACE) {
        return Err(format!(
            "simplex.toml must declare schema = \"{WORKSPACE}\""
        ));
    }
    let mut found = BTreeSet::new();
    for seat in seats(root, &doc) {
        if let Some(dir) = seat.strip_suffix("/simplex.toml")
            && root.join(&seat).is_file()
            && declared(&root.join(&seat))?
        {
            found.insert(dir.to_string());
        }
    }
    Ok(found.into_iter().collect())
}

pub(super) fn structure(doc: &toml::Table, invalid: &mut Vec<String>) {
    if doc.contains_key("tools") {
        invalid.push("simplex.toml forbids tools".into());
    }
    let Some(value) = doc.get("members") else {
        return;
    };
    let Some(items) = value.as_array() else {
        invalid.push("simplex.toml members must be an array".into());
        return;
    };
    for item in items {
        let Some(path) = item.as_str() else {
            invalid.push("simplex.toml members entry must be text".into());
            continue;
        };
        let trimmed = path.trim_end_matches('/');
        if !contained(trimmed) {
            invalid.push(format!(
                "simplex.toml member {path} must live under lemmas/<name> or apps/<name>"
            ));
        }
    }
}

pub(super) fn seats(root: &Path, doc: &toml::Table) -> BTreeSet<String> {
    let mut held = BTreeSet::new();
    for name in listed(doc, "lemmas") {
        let candidate = format!("lemmas/{name}");
        if contained(&candidate) {
            held.insert(format!("{candidate}/simplex.toml"));
        }
    }
    for path in listed(doc, "members") {
        let trimmed = path.trim_end_matches('/');
        if contained(trimmed) {
            held.insert(format!("{trimmed}/simplex.toml"));
        }
    }
    for folder in ["lemmas", "apps"] {
        walk(root, folder, &mut held);
    }
    held
}

pub(super) fn contained(path: &str) -> bool {
    if path.contains('\\') {
        return false;
    }
    let Some((head, tail)) = path.split_once('/') else {
        return false;
    };
    if !matches!(head, "lemmas" | "apps") {
        return false;
    }
    if tail.is_empty() || tail.contains('/') {
        return false;
    }
    !matches!(tail, "." | "..")
}

pub(super) fn locked(path: &str, locks: &BTreeSet<String>) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| locks.contains(name))
}

pub(super) fn member(path: &str) -> bool {
    let Some(rest) = path.strip_suffix("/simplex.toml") else {
        return false;
    };
    contained(rest)
}

pub(super) fn present(path: &Path) -> bool {
    path.exists() || path.is_symlink()
}

fn declared(path: &Path) -> Result<bool, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let doc = text
        .parse::<toml::Table>()
        .map_err(|error| format!("{} does not parse: {error}", path.display()))?;
    Ok(doc.get("schema").and_then(toml::Value::as_str) == Some(LEMMA))
}

fn walk(root: &Path, folder: &str, held: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
        return;
    };
    for entry in entries.flatten() {
        let leaf = entry.file_name().to_string_lossy().to_string();
        if entry.path().join("simplex.toml").exists() {
            held.insert(format!("{folder}/{leaf}/simplex.toml"));
        }
    }
}

fn listed(doc: &toml::Table, key: &str) -> Vec<String> {
    doc.get(key)
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::contained;

    #[test]
    fn members() {
        assert!(contained("lemmas/parcel"));
        assert!(contained("apps/probe"));
        assert!(!contained("lemmas/..\\tools"));
        assert!(!contained("lemmas/..\\..\\tools"));
        assert!(!contained("lemmas\\parcel"));
        assert!(!contained("apps/probe\\sub"));
        assert!(!contained("tools/guard"));
    }
}
