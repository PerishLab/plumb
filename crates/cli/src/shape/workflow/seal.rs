use super::coordinate::{Coordinate, digest, text};
use crate::catalog::rules::release as law;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const SCHEMA: &str = "simplex.seal/v1";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Locked {
    pub alias: String,
    pub coordinate: Coordinate,
    pub source: String,
    pub api: String,
    pub abi: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Seal {
    pub coordinate: Coordinate,
    pub source: String,
    pub api: String,
    pub abi: String,
    pub dependencies: Vec<Locked>,
}

impl Seal {
    pub fn parse(body: &str, seat: &str) -> Result<Self, String> {
        let doc = body
            .parse::<toml::Table>()
            .map_err(|error| format!("{seat} does not parse: {error}"))?;
        if doc.get("schema").and_then(toml::Value::as_str) != Some(SCHEMA) {
            return Err(format!("{seat} must declare schema = \"{SCHEMA}\""));
        }
        let coordinate = Coordinate {
            scope: text(&doc, "scope", seat, "seal")?,
            name: text(&doc, "name", seat, "seal")?,
            version: text(&doc, "version", seat, "seal")?,
            channel: text(&doc, "channel", seat, "seal")?,
        };
        coordinate.validate(seat, "seal")?;
        Ok(Self {
            coordinate,
            source: digest(&doc, "source", seat)?,
            api: digest(&doc, "api", seat)?,
            abi: digest(&doc, "abi", seat)?,
            dependencies: locked(&doc, seat)?,
        })
    }

    pub fn verify(home: &Path, targets: &[Coordinate]) -> Result<Vec<Self>, String> {
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        if !home.is_dir() {
            return Err(format!(
                "SIMPLEX_HOME {} is not an existing directory",
                home.display()
            ));
        }
        let mut seen = BTreeMap::new();
        let mut stack = BTreeSet::new();
        for target in targets {
            load(home, target, &mut seen, &mut stack)?;
        }
        Ok(seen.into_values().collect())
    }

    pub fn evolution(
        prior: &str,
        target: &str,
        before: &[Self],
        after: &[Self],
    ) -> Result<(), String> {
        let old = parsed(prior)?;
        let next = parsed(target)?;
        if next.major > old.major || next.minor > old.minor {
            return Ok(());
        }
        let prior = index(before)?;
        let current = index(after)?;
        let rule = law::SIMPLEX_SEAL_BOUNDARY.0;
        for (key, held) in &prior {
            let Some(now) = current.get(key) else {
                return Err(format!(
                    "patch release {target} removes lemma {}/{}; bump minor (Y) instead [{rule}]",
                    key.0, key.1
                ));
            };
            if now.api != held.api {
                return Err(format!(
                    "patch release {target} changes simplex.seal/v1 api fingerprint for {}/{} ({} -> {}); bump minor (Y) instead [{rule}]",
                    key.0, key.1, held.api, now.api
                ));
            }
            if now.abi != held.abi {
                return Err(format!(
                    "patch release {target} changes simplex.seal/v1 abi fingerprint for {}/{} ({} -> {}); bump minor (Y) instead [{rule}]",
                    key.0, key.1, held.abi, now.abi
                ));
            }
        }
        for key in current.keys() {
            if !prior.contains_key(key) {
                return Err(format!(
                    "patch release {target} adds lemma {}/{}; bump minor (Y) instead [{rule}]",
                    key.0, key.1
                ));
            }
        }
        Ok(())
    }
}

fn load(
    home: &Path,
    target: &Coordinate,
    seen: &mut BTreeMap<Coordinate, Seal>,
    stack: &mut BTreeSet<Coordinate>,
) -> Result<(), String> {
    if seen.contains_key(target) {
        return Ok(());
    }
    if !stack.insert(target.clone()) {
        return Err(format!(
            "cyclic simplex dependency seal {}",
            target.display()
        ));
    }
    let dir = home
        .join("store")
        .join(&target.scope)
        .join(&target.name)
        .join(&target.version)
        .join(&target.channel);
    let manifest = regular(&dir.join("seal.toml"), target)?;
    let archive = regular(&dir.join("source.tar"), target)?;
    let seal = Seal::parse(
        std::str::from_utf8(&manifest)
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
    let actual = plumb::depot::sha(&archive);
    if actual != seal.source {
        return Err(format!(
            "source.tar digest mismatch for {}: expected {}, got {actual}",
            target.display(),
            seal.source
        ));
    }
    for nested in &seal.dependencies {
        load(home, &nested.coordinate, seen, stack)?;
        let child = &seen[&nested.coordinate];
        if child.source != nested.source || child.api != nested.api || child.abi != nested.abi {
            return Err(format!(
                "transitive dependency {} in {} disagrees with store seal",
                nested.coordinate.display(),
                target.display()
            ));
        }
    }
    stack.remove(target);
    seen.insert(target.clone(), seal);
    Ok(())
}

fn regular(path: &Path, target: &Coordinate) -> Result<Vec<u8>, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| {
        format!(
            "missing verified simplex dependency {} at {}: {error}",
            target.display(),
            path.display()
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!(
            "simplex dependency {} artifact {} must be a regular file",
            target.display(),
            path.display()
        ));
    }
    std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn locked(doc: &toml::Table, seat: &str) -> Result<Vec<Locked>, String> {
    let Some(value) = doc.get("dependencies") else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("{seat} dependencies must be an array of tables"))?;
    let mut held = Vec::with_capacity(list.len());
    for item in list {
        let entry = item
            .as_table()
            .ok_or_else(|| format!("{seat} dependency entry must be a table"))?;
        let alias = text(entry, "alias", seat, "dependency")?;
        let coordinate = Coordinate {
            scope: text(entry, "scope", seat, "dependency")?,
            name: text(entry, "name", seat, "dependency")?,
            version: text(entry, "version", seat, "dependency")?,
            channel: text(entry, "channel", seat, "dependency")?,
        };
        coordinate.validate(seat, "dependency")?;
        held.push(Locked {
            alias,
            coordinate,
            source: digest(entry, "source", seat)?,
            api: digest(entry, "api", seat)?,
            abi: digest(entry, "abi", seat)?,
        });
    }
    held.sort();
    Ok(held)
}

fn index(seals: &[Seal]) -> Result<BTreeMap<(String, String), &Seal>, String> {
    let mut held = BTreeMap::new();
    for seal in seals {
        let key = (seal.coordinate.scope.clone(), seal.coordinate.name.clone());
        if held.insert(key.clone(), seal).is_some() {
            return Err(format!("duplicate simplex lemma seal {}/{}", key.0, key.1));
        }
    }
    Ok(held)
}

fn parsed(marker: &str) -> Result<semver::Version, String> {
    let trimmed = marker.strip_prefix('v').unwrap_or(marker);
    let base = trimmed.split('-').next().unwrap_or(trimmed);
    semver::Version::parse(base).map_err(|_| format!("invalid release version: {marker}"))
}
