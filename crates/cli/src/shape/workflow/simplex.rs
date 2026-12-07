use super::coordinate::{Coordinate, workspace};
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

#[derive(Clone, Debug, Default)]
pub struct Evidence {
    pub active: bool,
    pub external: Vec<External>,
    pub lemmas: Vec<Lemma>,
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
        for (path, body) in entries {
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
                if let Err(error) = workspace(entry, seat, alias) {
                    self.invalid.push(error);
                }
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
}

pub fn lemmas(root: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(root.join("simplex.toml"))
        .map_err(|error| format!("cannot read simplex.toml: {error}"))?;
    let doc = text
        .parse::<toml::Table>()
        .map_err(|error| format!("simplex.toml does not parse: {error}"))?;
    if doc.get("schema").and_then(toml::Value::as_str) != Some(WORKSPACE) {
        return Err(format!(
            "simplex.toml must declare schema = \"{WORKSPACE}\""
        ));
    }
    let mut found = BTreeSet::new();
    for seat in seats(root, &doc) {
        if let Some(dir) = seat.strip_suffix("/simplex.toml")
            && root.join(&seat).is_file()
            && declared(&root.join(&seat))?
        {
            found.insert(dir.to_string());
        }
    }
    Ok(found.into_iter().collect())
}

fn declared(path: &Path) -> Result<bool, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let doc = text
        .parse::<toml::Table>()
        .map_err(|error| format!("{} does not parse: {error}", path.display()))?;
    Ok(doc.get("schema").and_then(toml::Value::as_str) == Some(LEMMA))
}

fn seats(root: &Path, doc: &toml::Table) -> BTreeSet<String> {
    let mut held = BTreeSet::new();
    for name in listed(doc, "lemmas") {
        held.insert(format!("lemmas/{name}/simplex.toml"));
    }
    for path in listed(doc, "members") {
        let trimmed = path.trim_end_matches('/');
        if !trimmed.is_empty() && !trimmed.starts_with("tools/") {
            held.insert(format!("{trimmed}/simplex.toml"));
        }
    }
    for folder in ["lemmas", "apps"] {
        scan(root, folder, &mut held);
    }
    held
}

fn scan(root: &Path, folder: &str, held: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
        return;
    };
    for entry in entries.flatten() {
        let leaf = entry.file_name().to_string_lossy().to_string();
        if entry.path().join("simplex.toml").exists() {
            held.insert(format!("{folder}/{leaf}/simplex.toml"));
        }
    }
}

fn listed(doc: &toml::Table, key: &str) -> Vec<String> {
    doc.get(key)
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn locked(path: &str, locks: &BTreeSet<String>) -> bool {
    !path.starts_with("tools/")
        && path
            .rsplit('/')
            .next()
            .is_some_and(|name| locks.contains(name))
}

fn member(path: &str) -> bool {
    let Some(rest) = path.strip_suffix("/simplex.toml") else {
        return false;
    };
    let seat = rest.starts_with("lemmas/") || rest.starts_with("apps/");
    seat && rest.matches('/').count() == 1
}

fn present(path: &Path) -> bool {
    path.exists() || path.is_symlink()
}
