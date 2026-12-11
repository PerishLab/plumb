use super::{Coordinate, Locked, Seal};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

type Fetch<'a> = dyn Fn(&str) -> Result<Vec<u8>, String> + 'a;

pub(super) fn hydrate(
    home: &Path,
    targets: &[Coordinate],
    origin: &str,
    fetch: impl Fn(&str) -> Result<Option<Vec<u8>>, String>,
) -> Result<(), String> {
    let object = |path: &str| download(origin, path, &fetch);
    read(home, targets, Some(&object)).map(drop)
}

pub(super) fn world(
    home: &Path,
    targets: &[Coordinate],
    origin: &str,
    fetch: impl Fn(&str) -> Result<Option<Vec<u8>>, String>,
) -> Result<Vec<Seal>, String> {
    let object = |path: &str| download(origin, path, &fetch);
    let store = Store::new(home, Some(&object));
    super::world::select(targets, |target| store.inspect(target))
}

fn download(
    origin: &str,
    path: &str,
    fetch: &impl Fn(&str) -> Result<Option<Vec<u8>>, String>,
) -> Result<Vec<u8>, String> {
    let url = format!("{origin}/{path}");
    fetch(&url)?.ok_or_else(|| format!("missing public simplex artifact {url}"))
}

pub(super) fn read(
    home: &Path,
    targets: &[Coordinate],
    fetch: Option<&Fetch<'_>>,
) -> Result<Vec<Seal>, String> {
    let mut store = Store::new(home, fetch);
    for target in targets {
        target.validate("store", "coordinate")?;
        store.load(target, None)?;
    }
    Ok(store.seen.into_values().collect())
}

pub(super) struct Parcel {
    pub(super) seal: Seal,
    pending: Option<(std::path::PathBuf, Vec<u8>, Vec<u8>)>,
}

impl Parcel {
    pub(super) fn install(self) -> Result<Seal, String> {
        if let Some((dir, manifest, archive)) = self.pending {
            fs::create_dir_all(&dir)
                .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
            install(&dir, "source.tar", &archive)?;
            install(&dir, "seal.toml", &manifest)?;
        }
        Ok(self.seal)
    }
}

struct Store<'a> {
    home: &'a Path,
    fetch: Option<&'a Fetch<'a>>,
    seen: BTreeMap<Coordinate, Seal>,
    stack: BTreeSet<Coordinate>,
}

impl<'a> Store<'a> {
    fn new(home: &'a Path, fetch: Option<&'a Fetch<'a>>) -> Self {
        Self {
            home,
            fetch,
            seen: BTreeMap::new(),
            stack: BTreeSet::new(),
        }
    }

    fn load(&mut self, target: &Coordinate, pin: Option<&Locked>) -> Result<(), String> {
        if let Some(seal) = self.seen.get(target) {
            return agrees(seal, pin);
        }
        if !self.stack.insert(target.clone()) {
            return Err(format!(
                "cyclic simplex dependency seal {}",
                target.display()
            ));
        }
        let parcel = self.inspect(target)?;
        agrees(&parcel.seal, pin)?;
        for nested in &parcel.seal.dependencies {
            self.load(&nested.coordinate, Some(nested))?;
        }
        self.stack.remove(target);
        self.seen.insert(target.clone(), parcel.install()?);
        Ok(())
    }

    fn inspect(&self, target: &Coordinate) -> Result<Parcel, String> {
        target.validate("store", "coordinate")?;
        let dir = self.home.join("store").join(target.display());
        let manifest = artifact(&dir.join("seal.toml"))?;
        let archive = artifact(&dir.join("source.tar"))?;
        let fetched = manifest.is_none() || archive.is_none();
        let (manifest, archive) = match (manifest, archive) {
            (Some(manifest), Some(archive)) => (manifest, archive),
            (manifest, archive) => self.parcel(target, manifest, archive)?,
        };
        let seal = checked(target, &dir, &manifest, &archive)?;
        Ok(Parcel {
            seal,
            pending: fetched.then_some((dir, manifest, archive)),
        })
    }

    fn parcel(
        &self,
        target: &Coordinate,
        manifest: Option<Vec<u8>>,
        archive: Option<Vec<u8>>,
    ) -> Result<(Vec<u8>, Vec<u8>), String> {
        let key = target.display();
        let fetch = self.fetch.ok_or_else(|| {
            format!(
                "missing verified simplex dependency {key} in {}",
                self.home.display()
            )
        })?;
        let held = fetch(&format!("{key}/seal.toml"))?;
        let source = fetch(&format!("{key}/source.tar"))?;
        if manifest.is_some_and(|bytes| bytes != held)
            || archive.is_some_and(|bytes| bytes != source)
        {
            return Err(format!(
                "incomplete simplex parcel {key} disagrees with public artifacts"
            ));
        }
        Ok((held, source))
    }
}

pub(super) fn agrees(seal: &Seal, pin: Option<&Locked>) -> Result<(), String> {
    if let Some(pin) = pin
        && (&seal.source, &seal.api, &seal.abi) != (&pin.source, &pin.api, &pin.abi)
    {
        return Err(format!(
            "transitive dependency {} disagrees with its pinned seal",
            seal.coordinate.display()
        ));
    }
    Ok(())
}

fn checked(
    target: &Coordinate,
    dir: &Path,
    manifest: &[u8],
    archive: &[u8],
) -> Result<Seal, String> {
    let seal = Seal::parse(
        std::str::from_utf8(manifest)
            .map_err(|_| format!("seal.toml for {} is not UTF-8", target.display()))?,
        &dir.join("seal.toml").display().to_string(),
    )?;
    if &seal.coordinate != target {
        return Err(format!(
            "seal.toml coordinate {} differs from expected {}",
            seal.coordinate.display(),
            target.display()
        ));
    }
    let actual = plumb::depot::sha(archive);
    if actual != seal.source {
        return Err(format!(
            "source.tar digest mismatch for {}: expected {}, got {actual}",
            target.display(),
            seal.source
        ));
    }
    Ok(seal)
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(held) => Ok(Some(held)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
    }
}

fn artifact(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let Some(held) = metadata(path)? else {
        return Ok(None);
    };
    if !held.is_file() {
        return Err(format!(
            "simplex dependency artifact {} must be a regular file",
            path.display()
        ));
    }
    fs::read(path)
        .map(Some)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn install(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = dir.join(name);
    let failed = |error| format!("cannot install {}: {error}", path.display());
    let mut draft = tempfile::NamedTempFile::new_in(dir).map_err(failed)?;
    draft.write_all(bytes).map_err(failed)?;
    match draft.persist_noclobber(&path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == ErrorKind::AlreadyExists => {
            if artifact(&path)?.as_deref() == Some(bytes) {
                Ok(())
            } else {
                Err(format!(
                    "simplex store artifact {} disagrees with public artifact",
                    path.display()
                ))
            }
        }
        Err(error) => Err(failed(error.error)),
    }
}
