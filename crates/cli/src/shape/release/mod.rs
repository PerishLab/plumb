mod attachment;
mod depot;
mod executable;
pub(crate) mod identity;
pub(crate) mod migration;
mod package;
mod shape;
mod specs;
mod target;

pub use attachment::{Cargo, Cfworker, Chart, Input, Npm, Oci};
pub use depot::Depot;
pub use executable::{Binary, Executable};
pub use package::{Apk, Deb};
pub use shape::{Seed, Simplex};
pub use target::{Target, Windows};

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Spec {
    pub root: PathBuf,
    pub product: String,
    pub authority: String,
    pub binaries: Vec<String>,
    pub executables: Vec<Executable>,
    pub target: Vec<Target>,
    pub skill: bool,
    pub simplex: Option<Simplex>,
    pub cargo: Option<Cargo>,
    pub oci: Option<Oci>,
    pub chart: Option<Chart>,
    pub npm: Option<Npm>,
    pub cfworker: Option<Cfworker>,
    pub deb: Option<Deb>,
    pub apk: Option<Apk>,
    pub depot: Option<Depot>,
    pub windows: Option<Windows>,
    pub specs: Option<specs::Source>,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    identity: Identity,
    release: Raw,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Identity {
    ns: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Raw {
    product: Option<toml::Value>,
    authority: String,
    binaries: Vec<String>,
    targets: Option<Vec<String>>,
    binary: BTreeMap<String, Binary>,
    skill: bool,
    simplex: Option<Simplex>,
    cargo: Option<Cargo>,
    oci: Option<Oci>,
    chart: Option<Chart>,
    npm: Option<Npm>,
    cfworker: Option<Cfworker>,
    deb: Option<Deb>,
    apk: Option<Apk>,
    depot: Option<Depot>,
    windows: Option<Windows>,
    specs: Option<specs::Source>,
}
impl Spec {
    pub(crate) fn controller(root: &Path) -> Result<Self, String> {
        let manifest = root.join("plumb.toml");
        if manifest.is_file()
            && let Ok(spec) = Self::read(&manifest)
            && spec.product == "plumb"
        {
            return Ok(spec);
        }
        Self::resolve(root)
    }

    pub fn resolve(root: &Path) -> Result<Self, String> {
        Self::read(&root.join("plumb.toml"))
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let root = path
            .parent()
            .ok_or_else(|| format!("release manifest has no root: {}", path.display()))?;
        Self::decode(root, &text, &path.display().to_string())
    }

    pub(crate) fn decode(root: &Path, text: &str, subject: &str) -> Result<Self, String> {
        plumb::specs::Manifest::admit(text)?;
        let held: Manifest =
            toml::from_str(text).map_err(|error| format!("cannot parse {subject}: {error}"))?;
        let product = held.identity.ns;
        if held.release.product.is_some() {
            return Err(format!(
                "{subject} declares [release] product; the product name moved to [identity] ns"
            ));
        }
        let Raw {
            authority,
            binaries,
            targets,
            binary,
            skill,
            simplex,
            cargo,
            oci,
            chart,
            npm,
            cfworker,
            deb,
            apk,
            depot,
            windows,
            specs,
            ..
        } = held.release;
        if targets.as_ref().is_some_and(Vec::is_empty) {
            return Err("release must declare at least one target when targets is present".into());
        }
        let targets = targets.unwrap_or_default();
        let spec = Self {
            root: root.to_path_buf(),
            target: targets
                .iter()
                .map(|triple| target::resolve(triple))
                .collect::<Result<Vec<_>, _>>()?,
            executables: executable::resolve(&binaries, &targets, binary)?,
            product,
            authority,
            binaries,
            skill,
            simplex,
            cargo,
            oci,
            chart,
            npm,
            cfworker,
            deb,
            apk,
            depot,
            windows,
            specs,
        };
        spec.validate()?;
        Ok(spec)
    }

    fn attachments(&self) -> [Result<(), String>; 7] {
        [
            self.cargo.as_ref().map_or(Ok(()), Cargo::validate),
            self.oci.as_ref().map_or(Ok(()), |held| held.validate(self)),
            self.chart
                .as_ref()
                .map_or(Ok(()), |held| held.validate(&self.root)),
            self.npm
                .as_ref()
                .map_or(Ok(()), |held| held.validate(&self.root)),
            self.cfworker
                .as_ref()
                .map_or(Ok(()), |held| held.validate(&self.root)),
            self.deb.as_ref().map_or(Ok(()), |held| held.validate(self)),
            self.apk.as_ref().map_or(Ok(()), |held| held.validate(self)),
        ]
    }

    fn validate(&self) -> Result<(), String> {
        if let Some(simplex) = &self.simplex {
            let _: Option<&Seed> = simplex.seed.values().next();
            simplex.validate(self)?;
        }
        let binary = self.binary();
        if !binary {
            self.standalone()?;
            if !self.target.is_empty() && self.cargo.is_none() {
                return Err(
                    "release targets without binaries require a Cargo library declaration".into(),
                );
            }
        }
        token("[identity] ns", &self.product, false)?;
        if binary || !self.authority.is_empty() {
            plumb::seat::release::Authority::new(&self.authority)?;
        }
        if binary {
            let mut binaries = BTreeSet::new();
            for binary in &self.binaries {
                token("binary", binary, false)?;
                if !binaries.insert(binary) {
                    return Err(format!("duplicate binary {binary}"));
                }
            }
            if self.target.is_empty() {
                return Err("release must declare at least one target".into());
            }
        }
        let mut triples = BTreeSet::new();
        for target in &self.target {
            if !triples.insert(&target.triple) {
                return Err(format!("duplicate target {}", target.triple));
            }
            if binary {
                self.carried(target)?;
            }
        }
        if let Some(windows) = &self.windows {
            windows.validate(self)?;
        }
        if let Some(depot) = &self.depot {
            if self.authority.is_empty() {
                return Err("a depot declaration requires release authority".into());
            }
            depot.validate()?;
        }
        if let Some(specs) = &self.specs {
            if specs.version.is_none() && self.authority.is_empty() {
                return Err("[release.specs] without version requires release authority".into());
            }
            specs.validate(&self.product)?;
        }
        for held in self.attachments() {
            held?;
        }
        Ok(())
    }
}

pub(super) fn token(subject: &str, value: &str, upper: bool) -> Result<(), String> {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return Err(format!("{subject} cannot be empty"));
    };
    let head = if upper {
        first.is_ascii_uppercase()
    } else {
        first.is_ascii_lowercase()
    };
    let tail = |held: char| {
        held.is_ascii_digit()
            || if upper {
                held.is_ascii_uppercase() || held == '_'
            } else {
                held.is_ascii_lowercase() || held == '-'
            }
    };
    if !head || !chars.all(tail) {
        return Err(format!("invalid {subject}: {value}"));
    }
    Ok(())
}

#[cfg(test)]
mod proof;
