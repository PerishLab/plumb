use super::Spec;
use crate::shape::workflow::coordinate::dotted;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

impl Spec {
    pub fn binary(&self) -> bool {
        !self.binaries.is_empty()
    }

    pub fn attached(&self) -> bool {
        [
            self.cargo.is_some(),
            self.oci.is_some(),
            self.chart.is_some(),
            self.npm.is_some(),
            self.cfworker.is_some(),
            self.deb.is_some(),
            self.apk.is_some(),
            self.simplex.as_ref().is_some_and(Simplex::declared),
        ]
        .into_iter()
        .any(|held| held)
    }

    pub fn surface(&self) -> Vec<&'static str> {
        [
            (!self.binaries.is_empty(), "binary"),
            (self.simplex.is_some(), "simplex"),
            (self.deb.is_some(), "deb"),
            (self.apk.is_some(), "apk"),
            (self.cargo.is_some(), "cargo"),
            (self.chart.is_some(), "chart"),
            (self.npm.is_some(), "npm"),
            (self.cfworker.is_some(), "cfworker"),
            (self.oci.is_some(), "oci"),
        ]
        .into_iter()
        .filter(|(present, _)| *present)
        .map(|(_, name)| name)
        .collect()
    }

    pub(super) fn standalone(&self) -> Result<(), String> {
        if self.skill {
            return Err("a skill requires a binary release, whose CLI installs it".into());
        }
        if self.attached() {
            return Ok(());
        }
        Err("a release declares a binary shape or at least one attachment".into())
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Simplex {
    pub bootstrap: bool,
    pub seed: BTreeMap<String, Seed>,
    pub registry: Option<String>,
    pub lemmas: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seed {
    pub url: String,
    pub digest: String,
}

const NATIVE: [&str; 3] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
];

impl Simplex {
    pub fn validate(&self, spec: &Spec) -> Result<(), String> {
        mixed(spec)?;
        let tools = spec.root.join("tools");
        if tools.exists() || tools.is_symlink() {
            return Err("[release.simplex] forbids tools/".into());
        }
        regular(
            &spec.root.join("simplex.toml"),
            "[release.simplex] requires a regular simplex.toml",
        )?;
        self.lemmas(&spec.root)?;
        if spec.binary() {
            return self.programs(spec);
        }
        if !self.declared() {
            return Err("[release.simplex] requires at least one declared binary or lemma".into());
        }
        if self.bootstrap || !self.seed.is_empty() {
            return Err("[release.simplex] bootstrap and seed require declared binaries".into());
        }
        Ok(())
    }

    fn declared(&self) -> bool {
        self.lemmas.as_ref().is_some_and(|list| !list.is_empty())
    }

    pub(crate) fn lemmas(&self, root: &Path) -> Result<(), String> {
        if !self.declared() {
            return if self.registry.is_some() {
                Err("[release.simplex] registry requires non-empty lemmas".into())
            } else {
                Ok(())
            };
        }
        let name = self.registry.as_deref().unwrap_or("perish");
        if name != "perish" {
            return Err(format!("[release.simplex] unsupported registry {name}"));
        }
        let mut seen = BTreeSet::new();
        for seat in self.lemmas.as_deref().unwrap_or_default() {
            if !dotted(seat) {
                return Err(format!("[release.simplex] invalid lemma name {seat:?}"));
            }
            if !seen.insert(seat) {
                return Err(format!("[release.simplex] duplicate lemma {seat}"));
            }
            let error =
                format!("[release.simplex] lemma {seat} requires lemmas/{seat}/simplex.toml");
            let path = walked(root, &["lemmas", seat, "simplex.toml"], &error)?;
            regular(&path, &error)?;
        }
        Ok(())
    }

    fn programs(&self, spec: &Spec) -> Result<(), String> {
        folder(&spec.root.join("apps"), "[release.simplex] requires apps")?;
        for binary in &spec.binaries {
            program(&spec.root, binary)?;
        }
        for target in &spec.target {
            let triple = target.triple.as_str();
            if !NATIVE.contains(&triple) {
                return Err(format!("[release.simplex] unsupported target {triple}"));
            }
        }
        if self.bootstrap {
            bootstrap(spec)?;
        }
        if !self.seed.is_empty() {
            self.covered(spec)?;
        }
        Ok(())
    }

    fn covered(&self, spec: &Spec) -> Result<(), String> {
        let declared: BTreeSet<&str> = spec
            .target
            .iter()
            .map(|target| target.triple.as_str())
            .collect();
        let seeded: BTreeSet<&str> = self.seed.keys().map(String::as_str).collect();
        if declared != seeded {
            return Err(
                "[release.simplex.seed] must cover the exact declared release targets".into(),
            );
        }
        for seed in self.seed.values() {
            seed.check()?;
        }
        Ok(())
    }
}

impl Seed {
    fn check(&self) -> Result<(), String> {
        if !remote(&self.url) {
            return Err("[release.simplex.seed] url must be one https URL".into());
        }
        if !hashed(&self.digest) {
            return Err("[release.simplex.seed] digest must be 64 lowercase hex characters".into());
        }
        Ok(())
    }
}

fn mixed(spec: &Spec) -> Result<(), String> {
    let manifest = spec.root.join("Cargo.toml");
    if spec.cargo.is_some() || manifest.exists() || manifest.is_symlink() {
        return Err("[release.simplex] forbids Cargo.toml and [release.cargo]".into());
    }
    Ok(())
}

fn bootstrap(spec: &Spec) -> Result<(), String> {
    if !spec.binaries.iter().any(|name| name == "simplex") {
        return Err("[release.simplex] bootstrap requires binary simplex".into());
    }
    const ERROR: &str = "[release.simplex] bootstrap requires lemmas/cli/process.sx";
    let path = walked(&spec.root, &["lemmas", "cli", "process.sx"], ERROR)?;
    regular(&path, ERROR)
}

fn program(root: &Path, binary: &str) -> Result<(), String> {
    let error = format!("[release.simplex] binary {binary} requires apps/{binary}/main.sx");
    let seat = root.join("apps").join(binary);
    if seat.is_symlink() {
        return Err(error);
    }
    regular(&seat.join("main.sx"), &error)
}

fn walked(root: &Path, parts: &[&str], error: &str) -> Result<PathBuf, String> {
    let mut held = root.to_path_buf();
    for part in parts {
        held.push(part);
        if held.is_symlink() {
            return Err(error.into());
        }
    }
    Ok(held)
}

fn regular(path: &Path, error: &str) -> Result<(), String> {
    if path.is_symlink() || !path.is_file() {
        Err(error.into())
    } else {
        Ok(())
    }
}

fn folder(path: &Path, error: &str) -> Result<(), String> {
    if path.is_symlink() || !path.is_dir() {
        Err(error.into())
    } else {
        Ok(())
    }
}

fn remote(url: &str) -> bool {
    url.starts_with("https://")
        && url.len() > "https://".len()
        && !url
            .chars()
            .any(|held| held.is_whitespace() || held.is_control())
}

fn hashed(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .chars()
            .all(|held| matches!(held, '0'..='9' | 'a'..='f'))
}
