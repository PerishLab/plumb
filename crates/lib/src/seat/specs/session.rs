use std::collections::BTreeMap;
use std::path::Path;

use super::archive;
use super::authority::check;
use super::cache;
use super::fold::{self, Generation};
use super::seal::{self, Seal};
use super::world::{self, Canon};

#[derive(Clone, Debug)]
pub struct Bound {
    pub number: u64,
    pub generation: String,
}

#[derive(Clone, Debug)]
pub struct Query {
    pub version: String,
    pub issue: Option<Bound>,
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
    pub world: World,
}

pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<Option<Vec<u8>>, String>;

struct Layer {
    sequence: u64,
    generation: String,
    files: BTreeMap<String, Vec<u8>>,
}

pub struct Session<'a> {
    authority: &'a str,
    root: &'a Path,
    fetch: Fetch<'a>,
    local: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Index {
    schema: String,
    origin: String,
    digest: String,
    keys: Vec<String>,
    tip: u64,
}

impl<'a> Session<'a> {
    pub fn new(authority: &'a str, root: &'a Path, fetch: Fetch<'a>) -> Self {
        Self {
            authority,
            root,
            fetch,
            local: false,
        }
    }

    pub fn load(&self, ns: &str, query: &Query, refresh: bool) -> Result<World, String> {
        Ok(self.open(ns, query, refresh)?.world)
    }

    pub fn material(&self, ns: &str, version: &str, refresh: bool) -> Result<Material, String> {
        let query = Query {
            version: version.to_string(),
            issue: None,
        };
        self.open(ns, &query, refresh)
    }

    fn open(&self, ns: &str, query: &Query, refresh: bool) -> Result<Material, String> {
        check(self.authority, ns)?;
        fold::version(&query.version)?;
        if let Some(issue) = &query.issue {
            seal::hex(&issue.generation, "spec generation")?;
            if issue.number == 0 {
                return Err("spec issue number is empty".into());
            }
        }
        let origin = self.origin();
        let slot = world::slot(&origin, ns, query);
        let index = cache::index(self.root, &slot)?;
        if !refresh && let Some(bytes) = cache::read(&index)? {
            return self.cached(ns, query, &bytes);
        }
        let (material, mut keys, tip) = self.gather(ns, query, None)?;
        keys.sort();
        keys.dedup();
        let record = Index {
            schema: "specs.cache/v1".into(),
            origin: self.authority.to_string(),
            digest: material.world.digest.clone(),
            keys,
            tip,
        };
        let bytes = serde_json::to_vec(&record)
            .map_err(|error| format!("cannot encode spec cache: {error}"))?;
        cache::replace(&index, &bytes)?;
        Ok(material)
    }

    fn origin(&self) -> String {
        super::digest(self.authority.as_bytes())
    }

    fn cached(&self, ns: &str, query: &Query, bytes: &[u8]) -> Result<Material, String> {
        let held: Index = serde_json::from_slice(bytes)
            .map_err(|error| format!("cannot parse spec cache index: {error}"))?;
        if held.schema != "specs.cache/v1" {
            return Err("spec cache index schema is not specs.cache/v1".into());
        }
        if held.origin != self.authority {
            return Err("spec cache origin mismatch".into());
        }
        let session = Session {
            authority: self.authority,
            root: self.root,
            fetch: self.fetch,
            local: true,
        };
        let (material, _, _) = session.gather(ns, query, Some(held.tip))?;
        if material.world.digest != held.digest {
            return Err("spec cache digest mismatch".into());
        }
        Ok(material)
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
            world::apply(&mut files, &layer.files)?;
            chain.push((layer.sequence, layer.generation.clone()));
        }
        let issue = self.issue(ns, query, &mut files, &mut keys)?;
        let digest = Canon {
            ns,
            version: &query.version,
            baseline: &baseline.digest,
            chain: &chain,
            issue: issue.as_ref(),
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
                .map(|layer| Generation { files: layer.files })
                .collect(),
            world,
        };
        Ok((material, keys, sequence))
    }

    fn baseline(&self, ns: &str, query: &Query, seal: &Seal) -> Result<(), String> {
        if seal.kind != "baseline" {
            return Err("spec baseline seal does not match".into());
        }
        if seal.ns != ns || seal.version.as_deref() != Some(query.version.as_str()) {
            return Err("spec baseline seal does not match".into());
        }
        Ok(())
    }

    fn overlays(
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
            });
            sequence += 1;
            if sequence > 100_000 {
                return Err("spec overlay sequence is exhausted".into());
            }
        }
        Ok((overlays, sequence))
    }

    fn issue(
        &self,
        ns: &str,
        query: &Query,
        files: &mut BTreeMap<String, Vec<u8>>,
        keys: &mut Vec<String>,
    ) -> Result<Option<(u64, String)>, String> {
        let Some(bound) = &query.issue else {
            return Ok(None);
        };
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
        world::apply(files, &self.object(&seal, keys)?)?;
        Ok(Some((bound.number, bound.generation.clone())))
    }

    fn named(&self, key: &str, keys: &mut Vec<String>) -> Result<Seal, String> {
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

    fn object(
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
        let files = archive::unpack(&bytes)?;
        seal.bind(&files)?;
        cache::write(&path, &bytes)?;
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
            world::matched(&bytes, expect, key)?;
            return Ok(Some(bytes));
        }
        if self.local {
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
