use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Stats {
    placed: u64,
    rejected: u64,
}

struct Walker<'a> {
    target: &'a Path,
    stats: Stats,
}

pub(super) fn restore(source: &Path) -> Result<bool, String> {
    let target = plumb::specs::home()?;
    merge(source, &target)
}

pub(super) fn merge(source: &Path, target: &Path) -> Result<bool, String> {
    if let Ok(metadata) = std::fs::symlink_metadata(target)
        && (!metadata.is_dir() || metadata.file_type().is_symlink())
    {
        return Err("specs transport refuses a foreign directory".into());
    }
    let metadata = match std::fs::symlink_metadata(source) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.to_string()),
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Ok(false);
    }
    let mut walker = Walker {
        target,
        stats: Stats::default(),
    };
    walker.walk(source, &mut Vec::new())?;
    crate::diagnostic::event(
        "material.specs",
        || serde_json::json!({"placed": walker.stats.placed, "rejected": walker.stats.rejected}),
    );
    Ok(walker.stats.placed != 0)
}

impl Walker<'_> {
    fn walk(&mut self, directory: &Path, parts: &mut Vec<String>) -> Result<(), String> {
        let mut entries = std::fs::read_dir(directory)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                self.stats.rejected += 1;
                continue;
            };
            if !anchored(&name) {
                self.stats.rejected += 1;
                continue;
            }
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                self.stats.rejected += 1;
                continue;
            };
            if metadata.file_type().is_symlink() {
                self.stats.rejected += 1;
                continue;
            }
            parts.push(name);
            if metadata.is_dir() {
                self.walk(&path, parts)?;
            } else if metadata.is_file() {
                self.file(&path, parts)?;
            } else {
                self.stats.rejected += 1;
            }
            parts.pop();
        }
        Ok(())
    }

    fn file(&mut self, source: &Path, parts: &[String]) -> Result<(), String> {
        let Ok(bytes) = std::fs::read(source) else {
            self.stats.rejected += 1;
            return Ok(());
        };
        if !valid(parts, &bytes) {
            self.stats.rejected += 1;
            eprintln!(
                "guard material: rejected tampered spec cache entry {}",
                parts.join("/")
            );
            return Ok(());
        }
        match place(self.target, parts, &bytes) {
            Ok(true) => self.stats.placed += 1,
            Ok(false) => {}
            Err(_) => self.stats.rejected += 1,
        }
        Ok(())
    }
}

fn valid(parts: &[String], bytes: &[u8]) -> bool {
    let [head, version, bucket, name] = parts else {
        return false;
    };
    if head != "blob" || version != "v1" || bucket != "objects" {
        return false;
    }
    hex(name) && plumb::specs::digest(bytes) == *name
}

fn anchored(part: &str) -> bool {
    !part.is_empty() && !matches!(part, "." | "..") && !part.contains(['/', '\\'])
}

fn hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn place(root: &Path, parts: &[String], bytes: &[u8]) -> Result<bool, String> {
    let mut current = PathBuf::from(root);
    safe(&current, true)?;
    let (leaf, parents) = parts.split_last().ok_or("spec cache path is empty")?;
    for part in parents {
        current.push(part);
        safe(&current, true)?;
    }
    let destination = current.join(leaf);
    if let Ok(metadata) = std::fs::symlink_metadata(&destination) {
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err("specs transport refuses a foreign entry".into());
        }
        return Ok(false);
    }
    let mut staged =
        tempfile::NamedTempFile::new_in(&current).map_err(|error| error.to_string())?;
    staged.write_all(bytes).map_err(|error| error.to_string())?;
    staged
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    match staged.persist_noclobber(&destination) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error.to_string()),
    }
}

fn safe(path: &Path, directory: bool) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err("specs transport refuses a symlink".into())
        }
        Ok(metadata) if directory && metadata.is_dir() => Ok(()),
        Ok(_) => Err("specs transport refuses a foreign path".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(path).map_err(|error| error.to_string())
        }
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn blobs() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let target = root.path().join("target");
        let valid = b"verified spec object bytes";
        let sha = plumb::specs::digest(valid);
        let bad = "a".repeat(64);
        put(&source, &format!("blob/v1/objects/{sha}"), valid);
        put(&source, &format!("blob/v1/objects/{bad}"), b"tampered");
        put(&source, "blob/v1/objects/short", b"invalid");
        put(&source, "seal/origin/v1/probe/baselines/v1.0.0.json", b"{}");
        put(&source, "index/broken.json", b"not json");
        put(&source, "foreign/payload", b"ignored");

        assert!(merge(&source, &target).unwrap());
        assert_eq!(
            std::fs::read(target.join(format!("blob/v1/objects/{sha}"))).unwrap(),
            valid
        );
        assert!(!target.join(format!("blob/v1/objects/{bad}")).exists());
        assert!(!target.join("blob/v1/objects/short").exists());
        assert!(!target.join("seal").exists());
        assert!(!target.join("index").exists());
        assert!(!target.join("foreign/payload").exists());
    }

    #[test]
    fn fallback() {
        use std::collections::BTreeMap;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let seed = root.path().join("seed");
        let target = root.path().join("target");
        let authority = "https://specs.probe.example.invalid";
        let files = BTreeMap::from([("specs/unit.sx".to_string(), b"spec unit {}\n".to_vec())]);
        let bundle = plumb::specs::pack(&files).unwrap();
        let seal = plumb::specs::Seal::baseline(
            &plumb::specs::Claim {
                ns: "probe",
                generation: "",
                bundle: &bundle,
            },
            "v1.0.0",
            None,
            None,
        )
        .unwrap();
        let key = format!("v1/objects/{}", bundle.digest);
        let mut remote = BTreeMap::new();
        remote.insert(
            format!("{authority}/v1/probe/baselines/v1.0.0.json"),
            serde_json::to_vec(&seal).unwrap(),
        );
        remote.insert(format!("{authority}/{key}"), bundle.bytes.clone());
        let query = plumb::specs::Query {
            version: "v1.0.0".into(),
            issues: Vec::new(),
        };
        let fetch = |url: &str| Ok(remote.get(url).cloned());
        plumb::specs::Session::new(authority, &seed, &fetch)
            .load("probe", &query, false)
            .unwrap();

        put(&seed, &format!("blob/{key}"), b"corrupted archive bytes");
        put(&seed, "index/corrupt.json", b"{invalid");
        assert!(!merge(&seed, &target).unwrap());
        assert!(!target.join("index").exists());
        assert!(!target.join("seal").exists());
        assert!(!target.join(format!("blob/{key}")).exists());

        let fetches = AtomicUsize::new(0);
        let counted = |url: &str| {
            if url.ends_with(&key) {
                fetches.fetch_add(1, Ordering::SeqCst);
            }
            Ok(remote.get(url).cloned())
        };
        let loaded = plumb::specs::Session::new(authority, &target, &counted)
            .load("probe", &query, false)
            .unwrap();
        assert_eq!(loaded.files, files);
        assert_eq!(fetches.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn poisoned() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let target = root.path().join("target");
        let bad = "b".repeat(64);
        put(&source, &format!("blob/v1/objects/{bad}"), b"tampered");
        assert!(!merge(&source, &target).unwrap());
        assert!(!target.join(format!("blob/v1/objects/{bad}")).exists());
    }

    #[test]
    #[cfg(unix)]
    fn symlinks() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let target = root.path().join("target");
        let foreign = root.path().join("foreign");
        std::fs::write(&foreign, "owned").unwrap();
        std::fs::create_dir_all(source.join("blob/v1/objects")).unwrap();
        let sha = plumb::specs::digest(b"owned");
        std::os::unix::fs::symlink(&foreign, source.join(format!("blob/v1/objects/{sha}")))
            .unwrap();
        assert!(!merge(&source, &target).unwrap());
        assert!(!target.join(format!("blob/v1/objects/{sha}")).exists());

        std::os::unix::fs::symlink(&foreign, &target).unwrap();
        assert!(merge(&source, &target).is_err());
        assert_eq!(std::fs::read_to_string(&foreign).unwrap(), "owned");
    }
}
