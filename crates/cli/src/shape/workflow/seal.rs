use super::coordinate::{Coordinate, digest, text};
use crate::catalog::rules::release as law;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

mod store;
mod world;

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

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Shift {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Change {
    pub scope: String,
    pub name: String,
    pub added: bool,
    pub removed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<Shift>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abi: Option<Shift>,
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
        store::read(home, targets, None)
    }

    pub fn hydrate(home: &Path, targets: &[Coordinate]) -> Result<(), String> {
        store::hydrate(
            home,
            targets,
            "https://simplex.perish.uk",
            plumb::bucket::fetch,
        )
    }

    pub fn world(home: &Path, targets: &[Coordinate]) -> Result<Vec<Self>, String> {
        store::world(
            home,
            targets,
            "https://simplex.perish.uk",
            plumb::bucket::fetch,
        )
    }

    pub fn diff(before: &[Self], after: &[Self]) -> Result<Vec<Change>, String> {
        let prior = index(before)?;
        let current = index(after)?;
        let mut keys = BTreeSet::new();
        keys.extend(prior.keys().cloned());
        keys.extend(current.keys().cloned());
        let mut changes = Vec::new();
        for key in keys {
            match (prior.get(&key), current.get(&key)) {
                (Some(_), None) => changes.push(Change {
                    scope: key.0,
                    name: key.1,
                    added: false,
                    removed: true,
                    api: None,
                    abi: None,
                }),
                (None, Some(_)) => changes.push(Change {
                    scope: key.0,
                    name: key.1,
                    added: true,
                    removed: false,
                    api: None,
                    abi: None,
                }),
                (Some(held), Some(now)) => {
                    let api = (held.api != now.api).then(|| Shift {
                        before: held.api.clone(),
                        after: now.api.clone(),
                    });
                    let abi = (held.abi != now.abi).then(|| Shift {
                        before: held.abi.clone(),
                        after: now.abi.clone(),
                    });
                    if api.is_some() || abi.is_some() {
                        changes.push(Change {
                            scope: key.0,
                            name: key.1,
                            added: false,
                            removed: false,
                            api,
                            abi,
                        });
                    }
                }
                (None, None) => {}
            }
        }
        Ok(changes)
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
