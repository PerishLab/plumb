pub(crate) mod graph;
mod scan;

pub use scan::lemmas;

use super::coordinate::{Coordinate, workspace};
use scan::{locked, member, present, seats, structure};
use std::collections::BTreeSet;
use std::path::Path;

pub const WORKSPACE: &str = "simplex.workspace/v1";
pub const LEMMA: &str = "simplex.lemma/v1";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct External {
    pub seat: String,
    pub alias: String,
    pub coordinate: Coordinate,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Lemma {
    pub seat: String,
    pub coordinate: Coordinate,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Reference {
    pub seat: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Evidence {
    pub active: bool,
    pub external: Vec<External>,
    pub lemmas: Vec<Lemma>,
    pub references: Vec<Reference>,
    pub locks: Vec<String>,
    pub invalid: Vec<String>,
    pub unread: Vec<String>,
}

impl Evidence {
    pub fn read(root: &Path, locks: &BTreeSet<String>) -> Self {
        Self::collect(root, locks, None)
    }

    pub fn selected(root: &Path, paths: &[String]) -> Self {
        Self::collect(root, &BTreeSet::new(), Some(paths))
    }

    fn collect(root: &Path, locks: &BTreeSet<String>, paths: Option<&[String]>) -> Self {
        let manifest = root.join("simplex.toml");
        if !present(&manifest) {
            return Self::default();
        }
        let mut held = Self {
            active: true,
            ..Self::default()
        };
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            held.unread.push("cannot read simplex.toml".into());
            return held;
        };
        let Ok(doc) = text.parse::<toml::Table>() else {
            held.invalid.push("simplex.toml does not parse".into());
            return held;
        };
        if doc.get("schema").and_then(toml::Value::as_str) != Some(WORKSPACE) {
            held.invalid.push(format!(
                "simplex.toml must declare schema = \"{WORKSPACE}\""
            ));
            return held;
        }
        structure(&doc, &mut held.invalid);
        if present(&root.join("tools")) {
            held.invalid.push("simplex workspace forbids tools/".into());
        }
        held.forbid(root, locks);
        held.dependencies("simplex.toml", &doc);
        let members = if let Some(paths) = paths {
            paths
                .iter()
                .map(|path| format!("{path}/simplex.toml"))
                .collect()
        } else {
            seats(root, &doc)
        };
        for seat in members {
            held.member(root, &seat);
        }
        held.normalize();
        held
    }

    pub fn staged(entries: &[(String, String)], locks: &BTreeSet<String>) -> Result<Self, String> {
        let Some((_, text)) = entries.iter().find(|(path, _)| path == "simplex.toml") else {
            return Ok(Self::default());
        };
        let doc = text
            .parse::<toml::Table>()
            .map_err(|error| format!("simplex.toml does not parse: {error}"))?;
        if doc.get("schema").and_then(toml::Value::as_str) != Some(WORKSPACE) {
            return Err(format!(
                "simplex.toml must declare schema = \"{WORKSPACE}\""
            ));
        }
        let mut held = Self {
            active: true,
            ..Self::default()
        };
        structure(&doc, &mut held.invalid);
        for (path, body) in entries {
            if path == "tools" || path.starts_with("tools/") {
                held.invalid.push("simplex workspace forbids tools/".into());
            }
            if locked(path, locks) {
                held.locks.push(path.clone());
            } else if member(path) {
                held.inspect(path, body);
            }
        }
        held.dependencies("simplex.toml", &doc);
        held.normalize();
        Ok(held)
    }

    fn normalize(&mut self) {
        self.external.sort();
        self.external.dedup();
        self.lemmas.sort();
        self.lemmas.dedup();
        self.references.sort();
        self.references.dedup();
        self.locks.sort();
        self.locks.dedup();
        self.invalid.sort();
        self.invalid.dedup();
        self.unread.sort();
        self.unread.dedup();
    }

    fn forbid(&mut self, root: &Path, locks: &BTreeSet<String>) {
        for name in locks {
            if present(&root.join(name)) {
                self.locks.push(name.clone());
            }
        }
        for folder in ["lemmas", "apps"] {
            self.nested(root, folder, locks);
        }
    }

    fn nested(&mut self, root: &Path, folder: &str, locks: &BTreeSet<String>) {
        let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
            return;
        };
        for entry in entries.flatten() {
            let leaf = entry.file_name().to_string_lossy().to_string();
            for name in locks {
                if present(&entry.path().join(name)) {
                    self.locks.push(format!("{folder}/{leaf}/{name}"));
                }
            }
        }
    }

    fn member(&mut self, root: &Path, seat: &str) {
        let path = root.join(seat);
        if !present(&path) {
            return;
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => self.inspect(seat, &text),
            Err(error) => self.unread.push(format!("cannot read {seat}: {error}")),
        }
    }

    fn inspect(&mut self, seat: &str, text: &str) {
        let doc = match text.parse::<toml::Table>() {
            Ok(doc) => doc,
            Err(error) => {
                self.invalid.push(format!("{seat} does not parse: {error}"));
                return;
            }
        };
        if seat.starts_with("lemmas/") {
            self.header(seat, &doc);
        }
        self.dependencies(seat, &doc);
    }

    fn header(&mut self, seat: &str, doc: &toml::Table) {
        if doc.get("schema").and_then(toml::Value::as_str) != Some(LEMMA) {
            self.invalid
                .push(format!("{seat} must declare schema = \"{LEMMA}\""));
            return;
        }
        let Some(table) = doc.get("lemma").and_then(toml::Value::as_table) else {
            self.invalid
                .push(format!("{seat} requires a [lemma] table"));
            return;
        };
        match Coordinate::parse(table, seat, "[lemma]") {
            Ok(coordinate) => self.lemmas.push(Lemma {
                seat: seat.to_string(),
                coordinate,
            }),
            Err(error) => self.invalid.push(error),
        }
    }

    fn dependencies(&mut self, seat: &str, doc: &toml::Table) {
        let Some(value) = doc.get("dependencies") else {
            return;
        };
        let Some(table) = value.as_table() else {
            self.invalid
                .push(format!("{seat} [dependencies] must be a table"));
            return;
        };
        for (alias, item) in table {
            let Some(entry) = item.as_table() else {
                self.invalid.push(format!(
                    "{seat} dependency {alias} must be a workspace reference or exact 4-tuple table (scope, name, version, channel)"
                ));
                continue;
            };
            if entry.contains_key("workspace") {
                self.reference(entry, seat, alias);
                continue;
            }
            match Coordinate::parse(entry, seat, alias) {
                Ok(coordinate) => self.external.push(External {
                    seat: seat.to_string(),
                    alias: alias.clone(),
                    coordinate,
                }),
                Err(error) => self.invalid.push(error),
            }
        }
    }

    fn reference(&mut self, entry: &toml::Table, seat: &str, alias: &str) {
        if let Err(error) = workspace(entry, seat, alias) {
            self.invalid.push(error);
            return;
        }
        if let Some(name) = entry.get("workspace").and_then(toml::Value::as_str) {
            let name = if name == "*" { alias } else { name };
            self.references.push(Reference {
                seat: seat.to_string(),
                name: name.to_string(),
            });
        }
    }
}
