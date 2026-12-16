use std::collections::BTreeMap;
use std::path::{Component, Path};

pub(in crate::command::release) fn units(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let files = Harvest::collect(dir)?;
    if files.is_empty() {
        return Err("spec archive is empty".into());
    }
    Ok(files)
}

pub(super) fn optional(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    Harvest::collect(dir)
}

struct Harvest<'a> {
    root: &'a Path,
    files: BTreeMap<String, Vec<u8>>,
}

impl<'a> Harvest<'a> {
    fn collect(root: &'a Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let mut harvest = Self {
            root,
            files: BTreeMap::new(),
        };
        harvest.walk(root)?;
        Ok(harvest.files)
    }

    fn walk(&mut self, dir: &Path) -> Result<(), String> {
        let read = std::fs::read_dir(dir)
            .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        for entry in read {
            let entry = entry.map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            if meta.file_type().is_symlink() {
                return Err(format!("spec member is a link: {}", path.display()));
            }
            if meta.is_dir() {
                self.walk(&path)?;
                continue;
            }
            let key = self.member(&path)?;
            if !key.ends_with(".sx") {
                return Err(format!("spec member is not an sx file: {key}"));
            }
            let body = std::fs::read(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            self.files.insert(key, body);
        }
        Ok(())
    }

    fn member(&self, path: &Path) -> Result<String, String> {
        let relative = path
            .strip_prefix(self.root)
            .map_err(|_| "spec member escapes its directory".to_string())?;
        let mut key = String::new();
        for part in relative.components() {
            let Component::Normal(part) = part else {
                return Err("spec member escapes its directory".into());
            };
            if !key.is_empty() {
                key.push('/');
            }
            key.push_str(&part.to_string_lossy());
        }
        Ok(key)
    }
}
