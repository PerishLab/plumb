use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub fn home() -> Result<PathBuf, String> {
    place(
        std::env::var_os("SIMPLEX_HOME").as_deref(),
        crate::seat::home().as_deref(),
    )
}

pub fn place(simplex: Option<&OsStr>, user: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(value) = simplex.filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(value).join("cache").join("specs"));
    }
    let user = user.ok_or("cannot resolve spec cache: no HOME")?;
    Ok(user.join(".simplex").join("cache").join("specs"))
}

pub(super) fn blob(root: &Path, key: &str) -> Result<PathBuf, String> {
    anchored(root.join("blob"), key)
}

pub(super) fn seal(root: &Path, origin: &str, key: &str) -> Result<PathBuf, String> {
    anchored(root.join("seal"), &format!("{origin}/{key}"))
}

pub(super) fn index(root: &Path, slot: &str) -> Result<PathBuf, String> {
    anchored(root.join("index"), slot)
}

pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(format!("spec cache path is a link: {}", path.display()))
        }
        Ok(meta) if meta.is_file() => std::fs::read(path)
            .map(Some)
            .map_err(|error| format!("cannot read spec cache {}: {error}", path.display())),
        Ok(_) => Err(format!("spec cache path is not a file: {}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "cannot read spec cache {}: {error}",
            path.display()
        )),
    }
}

struct Slot<'a>(&'a Path);

impl Slot<'_> {
    fn store(&self, bytes: &[u8]) -> Result<(), String> {
        crate::seat::replace::write(self.0, bytes)
            .map_err(|error| format!("cannot place spec cache at {}: {error}", self.0.display()))
    }
}

pub(super) fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(held) = read(path)? {
        if held != bytes {
            return Err(format!("spec cache conflict at {}", path.display()));
        }
        return Ok(());
    }
    Slot(path).store(bytes)
}

pub(super) fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(held) = read(path)?
        && held == bytes
    {
        return Ok(());
    }
    Slot(path).store(bytes)
}

fn anchored(mut base: PathBuf, key: &str) -> Result<PathBuf, String> {
    if key.is_empty() || key.starts_with('/') || key.contains('\\') {
        return Err(format!("spec cache key is not anchored: {key}"));
    }
    if key.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err(format!("spec cache key is not anchored: {key}"));
    }
    for part in key.split('/') {
        base.push(part);
    }
    Ok(base)
}

#[cfg(test)]
mod tests {
    use super::{blob, index, place, seal};
    use std::path::Path;

    #[test]
    fn located() {
        let home = place(Some(std::ffi::OsStr::new("/tmp/simplex")), None).expect("simplex");
        assert_eq!(home, Path::new("/tmp/simplex/cache/specs"));
        let fallback = place(None, Some(Path::new("/home/seat"))).expect("home");
        assert_eq!(fallback, Path::new("/home/seat/.simplex/cache/specs"));
        assert!(place(Some(std::ffi::OsStr::new("")), None).is_err());

        let root = Path::new("cache-root");
        assert_eq!(
            blob(root, "v1/objects/abc").expect("blob"),
            root.join("blob").join("v1").join("objects").join("abc")
        );
        assert_eq!(
            seal(root, "origin-a", "v1/plumb/baselines/v1.0.0.json").expect("seal"),
            root.join("seal")
                .join("origin-a")
                .join("v1")
                .join("plumb")
                .join("baselines")
                .join("v1.0.0.json")
        );
        assert_eq!(
            index(root, "origin-a/plumb/v1.0.0/standing.json").expect("index"),
            root.join("index")
                .join("origin-a")
                .join("plumb")
                .join("v1.0.0")
                .join("standing.json")
        );
        assert!(blob(root, "v1\\objects\\abc").is_err());
        assert!(seal(root, "../escape", "v1/plumb/baselines/v1.0.0.json").is_err());
        assert!(blob(root, "../escape").is_err());
    }
}
