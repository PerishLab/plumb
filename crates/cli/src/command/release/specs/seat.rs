use super::{binding, harvest};
use crate::command::operator::vault::{self, Boundary, Point, Vault};
use plumb::specs::{Bound, Generation, Manifest, Next, Patch, Receipt, Snapshot, World};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct Seat<'a> {
    root: &'a Path,
}

pub struct Lodged<'a> {
    pub dir: Option<&'a Path>,
    pub issue: u64,
    pub retire: &'a [String],
    pub generation: Option<&'a str>,
    pub bind: bool,
}

pub struct Fold<'a> {
    pub from: Option<&'a str>,
    pub overlay: &'a [PathBuf],
    pub next: &'a Next<'a>,
    pub publish: bool,
    pub bind: bool,
}

impl<'a> Seat<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self { root }
    }

    pub fn authority(&self) -> Result<String, String> {
        plumb::specs::source(&document(self.root)?)
    }

    pub fn lodge(&self, input: &Lodged<'_>) -> Result<Receipt, String> {
        let text = document(self.root)?;
        let manifest = Manifest::parse(&text)?;
        let ns = manifest.namespace();
        let files = match input.dir {
            Some(dir) => harvest::optional(dir)?,
            None => BTreeMap::new(),
        };
        let retire = retires(input.retire)?;
        if files.is_empty() && retire.is_empty() {
            return Err("spec lodge requires --dir with .sx files or --retire".into());
        }
        let control = plumb::specs::Writer::declared(&manifest)?;
        let writer = plumb::specs::Writer::new(&control);
        if !retire.is_empty() {
            admit(&text, ns, &writer, &retire)?;
        }
        let patch = Patch {
            files: &files,
            retire: &retire,
        };
        let receipt = writer.patch(ns, input.issue, &patch, input.generation)?;
        if input.bind {
            binding::install(self.root, &text, input.issue, &receipt.generation)?;
        }
        Ok(receipt)
    }

    pub fn merge(
        &self,
        issue: u64,
        generation: &str,
        sequence: Option<u64>,
        version: Option<&str>,
    ) -> Result<Receipt, String> {
        let text = document(self.root)?;
        let manifest = Manifest::parse(&text)?;
        let ns = manifest.namespace();
        let version = match version {
            Some(held) => held,
            None => manifest.version()?,
        };
        let control = plumb::specs::Writer::declared(&manifest)?;
        let writer = plumb::specs::Writer::new(&control);
        let Some(sequence) = sequence else {
            return writer.append(ns, issue, generation, version);
        };
        let binding = plumb::specs::Binding {
            number: issue,
            generation,
            sequence,
            version,
        };
        writer.merge(ns, &binding)
    }

    pub fn pull(
        &self,
        version: Option<&str>,
        issues: &[Bound],
        refresh: bool,
    ) -> Result<World, String> {
        let text = document(self.root)?;
        let Some(version) = version else {
            let target = plumb::specs::declare(&text)?
                .ok_or("plumb specs pull requires [release.specs] or --version")?;
            return target.pull(issues, refresh);
        };
        let ns = plumb::specs::namespace(&text)?;
        let origin = plumb::specs::source(&text)?;
        let query = plumb::specs::Query {
            version: version.to_string(),
            issues: issues.to_vec(),
        };
        plumb::specs::pull(&origin, &ns, &query, refresh)
    }

    pub fn fold(&self, input: &Fold<'_>) -> Result<Snapshot, String> {
        let text = document(self.root)?;
        let manifest = Manifest::parse(&text)?;
        let from = match input.from {
            Some(held) => held,
            None => manifest.version()?,
        };
        let origin = manifest.source()?;
        let issues = manifest.issues()?;
        let mut extra = Vec::with_capacity(input.overlay.len());
        for dir in input.overlay {
            extra.push(Generation {
                files: harvest::units(dir)?,
                retire: Vec::new(),
            });
        }
        if input.publish {
            boundary(self.root, &text, from, input.next.version)?;
        }
        let control = input
            .publish
            .then(|| plumb::specs::Writer::declared(&manifest))
            .transpose()?;
        let snapshot = plumb::specs::Request {
            ns: manifest.namespace(),
            authority: &origin,
            from,
            issues: &issues,
            extra: &extra,
            next: input.next,
        }
        .run(control.as_ref())?;
        if input.bind {
            binding::fold(self.root, &text, &snapshot.version)?;
        }
        Ok(snapshot)
    }
}

fn retires(list: &[String]) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    for path in list {
        plumb::specs::admit(path)?;
        if !seen.insert(path.clone()) {
            return Err(format!("duplicate spec retire path: {path}"));
        }
    }
    Ok(seen.into_iter().collect())
}

fn admit(
    text: &str,
    ns: &str,
    writer: &plumb::specs::Writer<'_>,
    retire: &[String],
) -> Result<(), String> {
    let Some(target) = plumb::specs::declare(text)? else {
        return Ok(());
    };
    let standing = if let Some(version) = target.version.as_deref() {
        writer.standing(ns, &target.origin, version)?
    } else if target.release.is_some() {
        match target.pull(&[], false) {
            Ok(world) => world.files,
            Err(_) => return Ok(()),
        }
    } else {
        return Ok(());
    };
    for path in retire {
        if !standing.contains_key(path) {
            return Err(format!(
                "cannot retire missing spec path {path}: not present in standing baseline"
            ));
        }
    }
    Ok(())
}

fn boundary(root: &Path, text: &str, from: &str, next: &str) -> Result<(), String> {
    let parsed: vault::Manifest =
        toml::from_str(text).map_err(|error| format!("cannot parse plumb.toml: {error}"))?;
    let active = parsed
        .release
        .simplex
        .as_ref()
        .is_some_and(|simplex| !simplex.bootstrap && simplex.lemmas.is_some());
    if !active {
        return Ok(());
    }
    let vault = Vault::open(root, Some("origin"))?;
    let head = vault.commit("HEAD")?;
    let reference = format!("refs/tags/{from}");
    let prior = match vault.commit(&reference) {
        Ok(commit) => commit,
        Err(_) => {
            let listing = vault.listing().map_err(|error| {
                format!("cannot resolve baseline tag {from} for simplex seal boundary: {error}")
            })?;
            tagged(&listing, &reference).ok_or_else(|| {
                format!("cannot locate baseline tag {from} for simplex seal boundary")
            })?
        }
    };
    vault.verify(&Boundary {
        prior: Point {
            marker: from,
            reference: Some(&reference),
            commit: &prior,
        },
        candidate: Point {
            marker: next,
            reference: None,
            commit: &head,
        },
        target: next,
    })
}

fn tagged(listing: &str, reference: &str) -> Option<String> {
    let peeled = format!("{reference}^{{}}");
    listing
        .lines()
        .find_map(|line| {
            let (object, held) = line.split_once('\t')?;
            (held == peeled).then(|| object.to_string())
        })
        .or_else(|| {
            listing.lines().find_map(|line| {
                let (object, held) = line.split_once('\t')?;
                (held == reference).then(|| object.to_string())
            })
        })
}

fn document(root: &Path) -> Result<String, String> {
    let path = root.join("plumb.toml");
    std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}
