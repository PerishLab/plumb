use super::goods::{self, Good};
use std::fs::{self, File, Metadata};
use std::io::Read as _;
use std::path::{Path, PathBuf};

const WAYFINDER: &str = "rule://seat/wayfinder";

#[derive(Debug)]
pub(super) struct Brief {
    leaf: String,
    body: String,
    cap: Option<usize>,
    executable: bool,
}

impl Brief {
    pub(super) fn report(&self) -> String {
        let summary = format!("{}: {} bytes", self.leaf, self.body.len());
        match self.cap {
            Some(cap) => format!("{summary} within a cap of {cap}"),
            None => summary,
        }
    }

    pub(super) fn good(self) -> Good {
        goods::good(self.leaf, self.body.as_bytes(), self.executable)
    }
}

pub(super) fn read(dir: &Path) -> Result<Brief, String> {
    let rule = crate::catalog::member::parse(WAYFINDER)
        .and_then(|held| crate::catalog::member::member(&held))?;
    vet(dir, rule.leaf.as_deref().unwrap_or("SKILL.md"), rule.bytes)
}

pub(super) fn vet(dir: &Path, leaf: &str, cap: Option<usize>) -> Result<Brief, String> {
    let dir: PathBuf = dir.components().collect();
    let (path, held) = sole(&dir, leaf)?;
    if !held.is_file() {
        return Err(format!(
            "{} is not a regular file; a skill generation contains exactly one regular {leaf}",
            path.display()
        ));
    }
    limit(&path, held.len(), cap)?;
    Ok(Brief {
        leaf: leaf.into(),
        body: body(&path, cap)?,
        cap,
        executable: goods::executable(&held),
    })
}

fn sole(dir: &Path, leaf: &str) -> Result<(PathBuf, Metadata), String> {
    let root = fs::symlink_metadata(dir)
        .map_err(|error| format!("cannot inspect {}: {error}", dir.display()))?;
    if !root.is_dir() {
        return Err(format!(
            "{} is not a plain directory; a skill generation contains exactly one regular {leaf}",
            dir.display()
        ));
    }
    let name = Path::new(leaf);
    if name.file_name() != Some(name.as_os_str()) || leaf.contains('\\') {
        return Err(format!("{leaf} is not an anchored Depot path"));
    }
    let path = dir.join(leaf);
    let held = fs::symlink_metadata(&path)
        .map_err(|_| format!("{} carries no {leaf}; a skill is a brief", dir.display()))?;
    let mut entries =
        fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    let first = entries
        .next()
        .transpose()
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    if first.is_none_or(|entry| entry.file_name() != leaf) || entries.next().is_some() {
        return Err(format!(
            "{} carries entries beside {leaf}; a skill generation contains exactly one regular {leaf}",
            dir.display()
        ));
    }
    Ok((path, held))
}

fn body(path: &Path, cap: Option<usize>) -> Result<String, String> {
    let failure = |error| format!("cannot read {}: {error}", path.display());
    let file = File::open(path).map_err(failure)?;
    let bound = cap.map_or(u64::MAX, |bytes| (bytes as u64).saturating_add(1));
    let mut bytes = Vec::new();
    file.take(bound).read_to_end(&mut bytes).map_err(failure)?;
    limit(path, bytes.len() as u64, cap)?;
    if bytes.is_empty() {
        return Err(format!("{} is empty", path.display()));
    }
    String::from_utf8(bytes).map_err(|error| format!("{} is not UTF-8: {error}", path.display()))
}

fn limit(path: &Path, length: u64, cap: Option<usize>) -> Result<(), String> {
    if let Some(bytes) = cap
        && length > bytes as u64
    {
        return Err(format!(
            "{} carries {length} bytes where {WAYFINDER} caps {bytes}; see: plumb cookbook structure.seat-member",
            path.display()
        ));
    }
    Ok(())
}
