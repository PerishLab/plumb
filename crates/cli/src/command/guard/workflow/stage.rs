use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

pub struct Guard {
    root: PathBuf,
    prior: BTreeSet<String>,
    staged: Option<PathBuf>,
    keep: Option<PathBuf>,
}

impl Guard {
    pub fn enter(root: &Path, specs: Option<&BTreeMap<String, Vec<u8>>>) -> Result<Self, String> {
        let prior = untracked(root)?;
        let container = root.join(".simplex");
        if container.is_symlink() {
            return Err("guard/simplex refuses symlinked .simplex".into());
        }
        let target = container.join("specs");
        if target.exists() || target.is_symlink() {
            return Err("guard/simplex refuses pre-existing .simplex/specs".into());
        }
        let active = specs.filter(|files| !files.is_empty());
        if let Some(files) = active {
            preflight(files)?;
        }
        let keep = container
            .exists()
            .then(|| std::fs::canonicalize(&container).unwrap_or_else(|_| container.clone()));
        let guard = Self {
            root: root.to_path_buf(),
            prior,
            staged: active.is_some().then(|| target.clone()),
            keep,
        };
        if let Some(files) = active {
            materialize(&target, files)?;
        }
        Ok(guard)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(current) = untracked(&self.root) {
            for path in current.difference(&self.prior) {
                let full = self.root.join(path.trim_end_matches('/'));
                remove(&full);
                prune(&self.root, full.parent(), self.keep.as_deref());
            }
        }
        if let Some(staged) = &self.staged {
            remove(staged);
            prune(&self.root, staged.parent(), self.keep.as_deref());
        }
    }
}

fn preflight(files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for rel in files.keys() {
        safe(rel)?;
        let folded = rel.to_lowercase();
        if !seen.insert(folded) {
            return Err(format!(
                "guard/simplex refuses case-colliding spec path {rel}"
            ));
        }
    }
    Ok(())
}

fn materialize(target: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    std::fs::create_dir_all(target)
        .map_err(|error| format!("cannot create .simplex/specs: {error}"))?;
    for (rel, bytes) in files {
        place(target, rel, bytes)?;
    }
    Ok(())
}

fn place(target: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let clean = safe(rel)?;
    let mut cursor = target.to_path_buf();
    let mut parts = clean.components().peekable();
    while let Some(part) = parts.next() {
        cursor.push(part);
        if cursor.is_symlink() {
            return Err(format!("guard/simplex refuses symlinked spec path {rel}"));
        }
        if parts.peek().is_some() {
            std::fs::create_dir_all(&cursor)
                .map_err(|error| format!("cannot create spec directory {rel}: {error}"))?;
            continue;
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&cursor)
            .map_err(|error| format!("cannot create spec file {rel}: {error}"))?;
        file.write_all(bytes)
            .map_err(|error| format!("cannot write spec file {rel}: {error}"))?;
    }
    Ok(())
}

fn safe(path: &str) -> Result<PathBuf, String> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return Err(format!("unsafe spec path: {path}"));
    }
    if path.split('/').any(|part| !plumb::specs::portable(part)) {
        return Err(format!("unsafe spec path: {path}"));
    }
    let mut clean = PathBuf::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(segment) => clean.push(segment),
            _ => return Err(format!("unsafe spec path: {path}")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("unsafe spec path: {path}"));
    }
    Ok(clean)
}

fn remove(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() && !meta.file_type().is_symlink() {
        let _ = std::fs::remove_dir_all(path);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

fn prune(root: &Path, mut cursor: Option<&Path>, keep: Option<&Path>) {
    while let Some(dir) = cursor {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        if keep.is_some_and(|held| {
            dir == held || std::fs::canonicalize(dir).ok().as_deref() == Some(held)
        }) {
            break;
        }
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        cursor = dir.parent();
    }
}

fn untracked(root: &Path) -> Result<BTreeSet<String>, String> {
    let output = plumb::config::detached("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "--others", "-z"])
        .output()
        .map_err(|error| format!("cannot inspect Guard untracked state: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cannot inspect Guard untracked state: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{Guard, safe};
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::process::Command;

    fn git(root: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=Plumb",
                "-c",
                "user.email=p@example.invalid",
            ])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
    }

    #[test]
    fn aliasing() {
        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "-q"]);
        let files = BTreeMap::from([
            ("unit/Mark.sx".to_string(), b"one\n".to_vec()),
            ("unit/mark.sx".to_string(), b"two\n".to_vec()),
        ]);
        let error = Guard::enter(root.path(), Some(&files))
            .err()
            .expect("refuse case collision");
        assert!(error.contains("case-colliding"), "{error}");
        assert!(!root.path().join(".simplex").exists());
    }

    #[test]
    fn portable() {
        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "-q"]);
        for bad in [
            "a:b/mark.sx",
            "unit/a:b.sx",
            "dir./mark.sx",
            "dir /mark.sx",
            "unit/mark.sx.",
            "unit/mark.sx ",
            "con/mark.sx",
            "unit/NUL.sx",
            "unit/com0.sx",
            "unit/LPT9.extra.sx",
            "unit/a\x01b.sx",
            "unit/a\x7fb.sx",
            "unit/a|b.sx",
        ] {
            assert!(safe(bad).is_err(), "{bad}");
            let files = BTreeMap::from([
                ("unit/ok.sx".to_string(), b"ok\n".to_vec()),
                (bad.to_string(), b"bad\n".to_vec()),
            ]);
            assert!(Guard::enter(root.path(), Some(&files)).is_err(), "{bad}");
            assert!(!root.path().join(".simplex").exists(), "{bad}");
        }
    }

    #[test]
    fn preserved() {
        for name in [".simplex", ".SIMPLEX"] {
            let root = tempfile::tempdir().unwrap();
            git(root.path(), &["init", "-q"]);
            let container = root.path().join(name);
            std::fs::create_dir(&container).unwrap();
            for bad in [
                BTreeMap::from([
                    ("unit/ok.sx".to_string(), b"ok\n".to_vec()),
                    ("unit/a:b.sx".to_string(), b"bad\n".to_vec()),
                ]),
                BTreeMap::from([
                    ("unit/Mark.sx".to_string(), b"one\n".to_vec()),
                    ("unit/mark.sx".to_string(), b"two\n".to_vec()),
                ]),
            ] {
                assert!(Guard::enter(root.path(), Some(&bad)).is_err());
                assert!(container.is_dir());
                assert!(std::fs::read_dir(&container).unwrap().next().is_none());
            }
            let good = BTreeMap::from([("unit/mark.sx".to_string(), b"ok\n".to_vec())]);
            {
                let _guard = Guard::enter(root.path(), Some(&good)).unwrap();
                let build = root.path().join(".simplex/build/artifact.o");
                std::fs::create_dir_all(build.parent().unwrap()).unwrap();
                std::fs::write(&build, "tmp").unwrap();
            }
            assert!(container.is_dir());
            assert!(std::fs::read_dir(&container).unwrap().next().is_none());
        }
    }

    #[test]
    fn scratch() {
        for ignore in ["", ".simplex/\n"] {
            let root = tempfile::tempdir().unwrap();
            std::fs::write(root.path().join(".gitignore"), ignore).unwrap();
            let keep = root.path().join(".simplex/keep/prior.txt");
            std::fs::create_dir_all(keep.parent().unwrap()).unwrap();
            std::fs::write(&keep, "keep").unwrap();
            git(root.path(), &["init", "-q"]);
            git(root.path(), &["add", ".gitignore"]);
            let files = BTreeMap::from([("unit/mark.sx".to_string(), b"ok\n".to_vec())]);
            {
                let _guard = Guard::enter(root.path(), Some(&files)).unwrap();
                let build = root.path().join(".simplex/build/artifact.o");
                std::fs::create_dir_all(build.parent().unwrap()).unwrap();
                std::fs::write(&build, "tmp").unwrap();
            }
            assert!(keep.is_file());
            assert!(!root.path().join(".simplex/specs").exists());
            assert!(!root.path().join(".simplex/build").exists());
        }
    }
}
