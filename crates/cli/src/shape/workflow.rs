use std::collections::{BTreeMap, BTreeSet};

use plumb::rule::Probe;

pub mod coordinate;
mod infer;
mod prerequisite;
pub mod seal;
pub mod simplex;
pub use infer::{governed, include};
use prerequisite::{Tool, declarations};

pub struct Key {
    pub segments: Vec<String>,
    pub roots: Vec<String>,
    pub paths: Vec<String>,
}

const PLANES: [&str; 2] = ["guard", "ship"];

impl Key {
    pub fn lane(&self) -> String {
        self.segments.first().cloned().unwrap_or_default()
    }

    pub fn name(&self) -> String {
        match self.segments.split_first() {
            Some((lane, [])) => lane.clone(),
            Some((lane, rest)) => format!("{lane}/{}", rest.join(".")),
            None => String::new(),
        }
    }
}

#[derive(Default)]
pub struct Held {
    pub keys: Vec<Key>,
    probes: BTreeMap<String, Vec<Probe>>,
    tools: BTreeMap<String, Vec<Tool>>,
    pub refusal: Option<String>,
}

pub fn parse(text: &str) -> Held {
    let doc: toml::Table = match text.parse() {
        Ok(doc) => doc,
        Err(error) => return refuse(format!("cannot parse plumb.toml: {error}")),
    };
    let mut keys: Vec<Key> = Vec::new();
    if let Some(seat) = doc.get("workflow").and_then(|held| held.get("hash")) {
        let Some(seat) = seat.as_table() else {
            return refuse("workflow.hash must be a table".to_string());
        };
        if let Err(error) = walk(seat, &mut Vec::new(), &mut keys) {
            return refuse(error);
        }
    }
    for key in &keys {
        let plane = key.segments.first().cloned().unwrap_or_default();
        if !PLANES.contains(&plane.as_str()) {
            return refuse(format!(
                "workflow.hash names no action plane called {plane}"
            ));
        }
        if key.roots.is_empty() {
            return refuse(format!("{} declares no path", key.name()));
        }
    }
    let probes = match declarations::<Probe>(&doc, "probe") {
        Ok(found) => found,
        Err(error) => return refuse(error),
    };
    let tools = match declarations::<Tool>(&doc, "tool") {
        Ok(found) => found,
        Err(error) => return refuse(error),
    };
    match resolve(&keys) {
        Ok(found) => {
            for (key, paths) in keys.iter_mut().zip(found) {
                key.paths = paths;
            }
            Held {
                keys,
                probes,
                tools,
                refusal: None,
            }
        }
        Err(error) => refuse(error),
    }
}

#[derive(Clone, Copy, Default)]
pub struct Surface {
    pub cargo: bool,
    pub pnpm: bool,
    pub simplex: bool,
    pub plumb: bool,
    pub ectropy: bool,
}

pub fn inferred(surface: Surface) -> Held {
    let mut keys = Vec::new();
    if surface.cargo {
        keys.push(key("rust", "suite://cargo"));
        keys.push(key("test", "suite://cargo"));
    }
    if surface.pnpm {
        keys.push(key("web", "suite://pnpm"));
    }
    if surface.simplex {
        keys.push(key("simplex", "suite://simplex"));
    }
    if surface.plumb {
        keys.push(key("plumb", "*"));
    }
    if surface.ectropy {
        keys.push(key("ectropy", "*"));
    }
    match resolve(&keys) {
        Ok(found) => {
            for (key, paths) in keys.iter_mut().zip(found) {
                key.paths = paths;
            }
            Held {
                keys,
                probes: BTreeMap::new(),
                tools: BTreeMap::new(),
                refusal: None,
            }
        }
        Err(error) => refuse(error),
    }
}

fn key(name: &str, root: &str) -> Key {
    Key {
        segments: vec!["guard".to_string(), name.to_string()],
        roots: vec![root.to_string()],
        paths: Vec::new(),
    }
}

fn resolve(keys: &[Key]) -> Result<Vec<Vec<String>>, String> {
    let index: BTreeMap<String, usize> = keys
        .iter()
        .enumerate()
        .map(|(at, key)| (key.name(), at))
        .collect();
    let mut found = Vec::new();
    for at in 0..keys.len() {
        let mut seen = Vec::new();
        found.push(gather(keys, &index, at, &mut seen)?);
    }
    Ok(found)
}

fn gather(
    keys: &[Key],
    index: &BTreeMap<String, usize>,
    at: usize,
    seen: &mut Vec<usize>,
) -> Result<Vec<String>, String> {
    if seen.contains(&at) {
        return Err(format!("{} takes part in a key cycle", keys[at].name()));
    }
    seen.push(at);
    let mut held = BTreeSet::new();
    for root in &keys[at].roots {
        if let Some(name) = root.strip_prefix("key://") {
            let next = index
                .get(name)
                .ok_or_else(|| format!("{} names no key called {name}", keys[at].name()))?;
            held.extend(gather(keys, index, *next, seen)?);
            continue;
        }
        if let Some(name) = root.strip_prefix("suite://") {
            held.extend(suite(name, &keys[at].name())?);
            continue;
        }
        held.insert(root.clone());
    }
    seen.pop();
    Ok(held.into_iter().collect())
}

fn walk(seat: &toml::Table, segments: &mut Vec<String>, keys: &mut Vec<Key>) -> Result<(), String> {
    for (name, value) in seat {
        segments.push(name.clone());
        let held = match value {
            toml::Value::Table(inner) => walk(inner, segments, keys),
            toml::Value::Array(list) => leaf(list, name).map(|roots| {
                keys.push(Key {
                    segments: segments.clone(),
                    roots,
                    paths: Vec::new(),
                });
            }),
            _ => Err(format!("{name} must hold a table or a list of paths")),
        };
        held?;
        segments.pop();
    }
    Ok(())
}

fn leaf(list: &[toml::Value], name: &str) -> Result<Vec<String>, String> {
    list.iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("{name} declares a path that is not text"))
        })
        .collect()
}

const CARGO: [&str; 6] = [
    ".cargo",
    "Cargo.lock",
    "Cargo.toml",
    "clippy.toml",
    "crates",
    "rustfmt.toml",
];

const PNPM: [&str; 7] = [
    "apps",
    "biome.json",
    "package.json",
    "packages",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "tsconfig.json",
];

const SIMPLEX: [&str; 4] = ["apps", "lemmas", "simplex.toml", "tools"];

fn suite(name: &str, key: &str) -> Result<Vec<String>, String> {
    let held: &[&str] = match name {
        "cargo" => &CARGO,
        "pnpm" => &PNPM,
        "simplex" => &SIMPLEX,
        _ => return Err(format!("{key} names no suite called {name}")),
    };
    Ok(held.iter().map(|path| (*path).to_string()).collect())
}

fn refuse(message: String) -> Held {
    Held {
        keys: Vec::new(),
        probes: BTreeMap::new(),
        tools: BTreeMap::new(),
        refusal: Some(message),
    }
}
