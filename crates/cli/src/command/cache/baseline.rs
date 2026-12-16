use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub(crate) const SCHEMA: &str = "plumb.runtime-baseline/v1";
pub(crate) const FILE: &str = "runtime-baseline.json";
pub(crate) const LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Baseline {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub repository: String,
    pub run: u64,
    pub attempt: u64,
    pub tree: String,
    pub commit: String,
    pub guard: plumb::guard::Descriptor,
    pub digest: String,
}

#[derive(Clone, Copy)]
pub(crate) struct Slot<'a> {
    home: &'a Path,
    file: &'a Path,
}

pub(crate) fn path(home: &Path) -> PathBuf {
    home.join("cache/transport").join(FILE)
}

pub(crate) fn read(home: &Path) -> Result<Option<Baseline>, String> {
    let file = path(home);
    Slot::new(home, &file).read()
}

impl<'a> Slot<'a> {
    pub(crate) fn new(home: &'a Path, file: &'a Path) -> Self {
        Self { home, file }
    }

    fn marker(&self) -> PathBuf {
        self.home.join("state/guard/runtime-baseline.stale")
    }

    pub(crate) fn miss(&self, event: &'static str, reason: &str) {
        match self.clear() {
            Ok(()) => {
                let _ = std::fs::remove_file(self.marker());
                crate::diagnostic::event(event, || serde_json::json!({"reason": reason}));
            }
            Err(error) => {
                let _ = plumb::replace::write(&self.marker(), b"stale\n");
                eprintln!("guard material: {error}");
                crate::diagnostic::event(
                    "runtime.baseline.stale",
                    || serde_json::json!({"reason": reason, "error": error}),
                );
            }
        }
    }

    fn clear(&self) -> Result<(), String> {
        let meta = match std::fs::symlink_metadata(self.file) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("cannot inspect stale runtime baseline: {error}")),
        };
        if !meta.is_file() && !meta.file_type().is_symlink() {
            return Err("stale runtime baseline is not a removable file".into());
        }
        let Err(error) = std::fs::remove_file(self.file) else {
            return Ok(());
        };
        if error.kind() == std::io::ErrorKind::NotFound {
            return Ok(());
        }
        if meta.is_file() && std::fs::write(self.file, b"").is_ok() {
            return Ok(());
        }
        Err(format!("cannot invalidate stale runtime baseline: {error}"))
    }

    pub(crate) fn write(&self, baseline: &Baseline) -> Result<(), String> {
        if let Some(parent) = self.file.parent()
            && foreign(parent, true)
        {
            return Err("runtime baseline refuses a foreign directory".into());
        }
        if foreign(self.file, false) {
            return Err("runtime baseline refuses a foreign file".into());
        }
        let bytes = serde_json::to_vec_pretty(baseline).map_err(|error| error.to_string())?;
        plumb::replace::write(self.file, &bytes).map_err(|error| error.to_string())?;
        let _ = std::fs::remove_file(self.marker());
        Ok(())
    }

    pub(crate) fn read(&self) -> Result<Option<Baseline>, String> {
        if std::fs::symlink_metadata(self.marker()).is_ok() {
            return Err("runtime baseline was marked stale".into());
        }
        let meta = match std::fs::symlink_metadata(self.file) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > LIMIT {
            return Err("runtime baseline file is invalid".into());
        }
        let parent = self.file.parent().ok_or("runtime baseline has no parent")?;
        tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| format!("runtime baseline directory is not writable: {error}"))?;
        let raw = std::fs::read(self.file).map_err(|e| e.to_string())?;
        let held: Baseline = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        if held.schema.as_deref().is_some_and(|s| s != SCHEMA) || held.run == 0 || held.attempt == 0
        {
            return Err("runtime baseline metadata is invalid".into());
        }
        if held.tree != held.guard.tree {
            return Err("runtime baseline tree disagrees with guard proof".into());
        }
        held.guard.validate()?;
        if plumb::guard::Runtime::seal(&held.commit, &held.guard)? != held.digest {
            return Err("runtime baseline digest disagrees with claim".into());
        }
        Ok(Some(held))
    }
}

fn foreign(path: &Path, directory: bool) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    if directory {
        !meta.is_dir()
    } else {
        !meta.is_file()
    }
}
