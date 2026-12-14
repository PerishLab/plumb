mod index;

use std::collections::BTreeMap;
use std::path::Path;

use super::archive;
use super::cache;
use super::fold::{self, Baseline, Generation, Slot};
use super::seal::{self, Seal};
use super::world::{self, Canon};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bound {
    pub number: u64,
    pub generation: String,
}

#[derive(Clone, Debug)]
pub struct Query {
    pub version: String,
    pub issues: Vec<Bound>,
}

#[derive(Clone, Debug)]
pub struct World {
    pub digest: String,
    pub version: String,
    pub files: BTreeMap<String, Vec<u8>>,
    pub overlays: Vec<u64>,
}

#[derive(Clone, Debug)]
pub struct Material {
    pub version: String,
    pub files: BTreeMap<String, Vec<u8>>,
    pub overlays: Vec<Generation>,
    pub issues: Vec<Slot>,
    pub world: World,
}

#[derive(Clone, Debug)]
pub struct Sources {
    pub baseline: Baseline,
    pub overlays: Vec<Generation>,
    pub issues: Vec<Slot>,
}

pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<Option<Vec<u8>>, String>;

struct Applied {
    chain: Vec<(u64, String)>,
    slots: Vec<Slot>,
}

pub(super) struct Layer {
    pub(super) sequence: u64,
    pub(super) generation: String,
    pub(super) files: BTreeMap<String, Vec<u8>>,
    pub(super) retire: Vec<String>,
}

pub struct Session<'a> {
    authority: &'a str,
    root: &'a Path,
    fetch: Fetch<'a>,
    mode: Mode,
}

#[derive(Clone, Copy)]
enum Mode {
    Fill,
    Local,
    Refresh,
}

impl<'a> Session<'a> {
    pub fn new(authority: &'a str, root: &'a Path, fetch: Fetch<'a>) -> Self {
        Self {
            authority,
            root,
            fetch,
            mode: Mode::Fill,
        }
    }

    pub fn load(&self, ns: &str, query: &Query, refresh: bool) -> Result<World, String> {
        Ok(self.open(ns, query, refresh)?.world)
    }

    pub fn material(&self, ns: &str, version: &str, refresh: bool) -> Result<Material, String> {
        let query = Query {
            version: version.to_string(),
            issues: Vec::new(),
        };
        self.open(ns, &query, refresh)
    }

    pub fn inspect(&self, ns: &str, query: &Query, refresh: bool) -> Result<Material, String> {
        self.open(ns, query, refresh)
    }

    fn gather(
        &self,
        ns: &str,
        query: &Query,
        tip: Option<u64>,
    ) -> Result<(Material, Vec<String>, u64), String> {
        let mut keys = Vec::new();
        let key = seal::baseline(ns, &query.version);
        let baseline = self.named(&key, &mut keys)?;
        self.baseline(ns, query, &baseline)?;
        let origin = self.object(&baseline, &mut keys)?;
        let (overlays, sequence) = self.overlays(ns, &query.version, tip, &mut keys)?;
        let mut files = origin.clone();
        let mut chain = Vec::new();
        for layer in &overlays {
            let label = format!("spec overlay {}", layer.sequence);
            world::apply(&mut files, &layer.files, &layer.retire, &label)?;
            chain.push((layer.sequence, layer.generation.clone()));
        }
        let applied = self.issues(ns, query, &mut files, &mut keys)?;
        world::check(&files)?;
        let digest = Canon {
            ns,
            version: &query.version,
            baseline: &baseline.digest,
            chain: &chain,
            issues: &applied.chain,
            files: &files,
        }
        .digest();
        let world = World {
            digest,
            version: query.version.clone(),
            files,
            overlays: chain.iter().map(|(sequence, _)| *sequence).collect(),
        };
        let material = Material {
            version: query.version.clone(),
            files: origin,
            overlays: overlays
                .into_iter()
                .map(|layer| Generation {
                    files: layer.files,
                    retire: layer.retire,
                })
                .collect(),
            issues: applied.slots,
            world,
        };
        Ok((material, keys, sequence))
    }

    pub(super) fn baseline(&self, ns: &str, query: &Query, seal: &Seal) -> Result<(), String> {
        if seal.kind != "baseline" {
            return Err("spec baseline seal does not match".into());
        }
        if seal.ns != ns || seal.version.as_deref() != Some(query.version.as_str()) {
            return Err("spec baseline seal does not match".into());
        }
        Ok(())
    }

    pub(super) fn overlays(
        &self,
        ns: &str,
        version: &str,
        tip: Option<u64>,
        keys: &mut Vec<String>,
    ) -> Result<(Vec<Layer>, u64), String> {
        let mut overlays = Vec::new();
        let mut sequence = 1u64;
        loop {
            if tip == Some(sequence) {
                break;
            }
            let key = seal::overlay(ns, version, sequence);
            let Some(seal) = self.optional(&key, keys)? else {
                break;
            };
            let generation = seal
                .generation
                .clone()
                .ok_or("spec overlay seal names no generation")?;
            if seal.kind != "overlay" || seal.ns != ns {
                return Err(format!("spec overlay {sequence} does not match"));
            }
            if seal.sequence != Some(sequence) || seal.version.as_deref() != Some(version) {
                return Err(format!("spec overlay {sequence} does not match"));
            }
            let files = self.object(&seal, keys)?;
            overlays.push(Layer {
                sequence,
                generation,
                files,
                retire: seal.retire,
            });
            sequence += 1;
            if sequence > 100_000 {
                return Err("spec overlay sequence is exhausted".into());
            }
        }
        Ok((overlays, sequence))
    }

    pub(super) fn seal(
        &self,
        ns: &str,
        bound: &Bound,
        keys: &mut Vec<String>,
    ) -> Result<Seal, String> {
        let key = seal::issue(ns, bound.number, &bound.generation);
        let seal = self.named(&key, keys)?;
        if seal.kind != "issue" || seal.ns != ns {
            return Err("spec issue seal does not match".into());
        }
        if seal.issue != Some(bound.number) {
            return Err("spec issue seal does not match".into());
        }
        if seal.generation.as_deref() != Some(bound.generation.as_str()) {
            return Err("spec issue seal does not match".into());
        }
        Ok(seal)
    }

    fn issues(
        &self,
        ns: &str,
        query: &Query,
        files: &mut BTreeMap<String, Vec<u8>>,
        keys: &mut Vec<String>,
    ) -> Result<Applied, String> {
        let mut chain = Vec::with_capacity(query.issues.len());
        let mut slots = Vec::with_capacity(query.issues.len());
        let mut touched = BTreeMap::new();
        for bound in &query.issues {
            let seal = self.seal(ns, bound, keys)?;
            let members = self.object(&seal, keys)?;
            world::touch(&mut touched, bound.number, &members, &seal.retire)?;
            let label = format!("spec issue #{}", bound.number);
            world::apply(files, &members, &seal.retire, &label)?;
            chain.push((bound.number, bound.generation.clone()));
            slots.push(Slot {
                number: bound.number,
                files: members,
                retire: seal.retire,
            });
        }
        Ok(Applied { chain, slots })
    }

    pub(super) fn named(&self, key: &str, keys: &mut Vec<String>) -> Result<Seal, String> {
        self.optional(key, keys)?
            .ok_or_else(|| format!("spec object {key} is missing"))
    }

    fn optional(&self, key: &str, keys: &mut Vec<String>) -> Result<Option<Seal>, String> {
        let path = cache::seal(self.root, &self.origin(), key)?;
        let Some(bytes) = self.obtain(&path, key, None)? else {
            return Ok(None);
        };
        let seal = Seal::parse(&bytes)?;
        cache::write(&path, &bytes)?;
        keys.push(key.to_string());
        Ok(Some(seal))
    }

    pub(super) fn object(
        &self,
        seal: &Seal,
        keys: &mut Vec<String>,
    ) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let key = seal::object(&seal.digest);
        let path = cache::blob(self.root, &key)?;
        let bytes = self
            .obtain(&path, &key, Some(&seal.digest))?
            .ok_or_else(|| format!("spec object {} is missing", seal.digest))?;
        if bytes.len() as u64 != seal.size {
            return Err("spec archive is truncated".into());
        }
        let files = archive::open(&bytes, !seal.retire.is_empty())?;
        seal.bind(&files)?;
        if matches!(self.mode, Mode::Refresh) {
            cache::replace(&path, &bytes)?;
        } else {
            cache::write(&path, &bytes)?;
        }
        keys.push(key);
        Ok(files)
    }

    fn obtain(
        &self,
        path: &Path,
        key: &str,
        expect: Option<&str>,
    ) -> Result<Option<Vec<u8>>, String> {
        if let Some(bytes) = cache::read(path)? {
            match world::matched(&bytes, expect, key) {
                Ok(()) => return Ok(Some(bytes)),
                Err(error) if !matches!(self.mode, Mode::Refresh) => return Err(error),
                Err(_) => {}
            }
        }
        if matches!(self.mode, Mode::Local) {
            return Err(format!("spec cache missed {key}"));
        }
        let url = format!("{}/{key}", self.authority.trim_end_matches('/'));
        match (self.fetch)(&url)? {
            None => Ok(None),
            Some(bytes) => {
                world::matched(&bytes, expect, key)?;
                Ok(Some(bytes))
            }
        }
    }
}

#[cfg(feature = "depot")]
pub(super) const TRANSPORT: Fetch<'static> = &crate::seat::bucket::secure;

#[cfg(feature = "depot")]
pub fn pull(authority: &str, ns: &str, query: &Query, refresh: bool) -> Result<World, String> {
    let root = cache::home()?;
    Session::new(authority, &root, TRANSPORT).load(ns, query, refresh)
}
