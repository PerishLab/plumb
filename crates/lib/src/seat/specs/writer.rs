use std::collections::{BTreeMap, BTreeSet};

use super::archive;
use super::authority::Manifest;
use super::cache;
use super::fold::{Generation, Layers, Next, Snapshot};
use super::seal::{self, Claim, History, Seal};
use super::session::{Bound, Query, Session};
use crate::seat::bucket::{Condition, Control, Outcome, Policy};

mod overlay;

#[derive(Clone, Debug)]
pub struct Receipt {
    pub generation: String,
    pub digest: String,
    pub key: String,
}

pub struct Writer<'a> {
    control: &'a Control,
}

pub struct Patch<'a> {
    pub files: &'a BTreeMap<String, Vec<u8>>,
    pub retire: &'a [String],
}

pub struct Binding<'a> {
    pub number: u64,
    pub generation: &'a str,
    pub sequence: u64,
    pub version: &'a str,
}

pub struct Request<'a> {
    pub ns: &'a str,
    pub authority: &'a str,
    pub from: &'a str,
    pub issues: &'a [Bound],
    pub extra: &'a [Generation],
    pub next: &'a Next<'a>,
}

impl<'a> Writer<'a> {
    pub fn new(control: &'a Control) -> Self {
        Self { control }
    }

    pub fn open() -> Result<Control, String> {
        Self::connect(field("BUCKET")?)
    }

    pub fn declared(manifest: &Manifest) -> Result<Control, String> {
        let explicit = match std::env::var("PLUMB_SPECS_BUCKET") {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(error) => return Err(format!("cannot read PLUMB_SPECS_BUCKET: {error}")),
        };
        Self::connect(manifest.bucket(explicit)?)
    }

    fn connect(bucket: String) -> Result<Control, String> {
        Control::new(
            field("ACCESS_KEY_ID")?,
            secret()?,
            bucket,
            field("ENDPOINT")?,
        )
    }

    pub fn lodge(
        &self,
        ns: &str,
        number: u64,
        files: &BTreeMap<String, Vec<u8>>,
        generation: Option<&str>,
    ) -> Result<Receipt, String> {
        let patch = Patch { files, retire: &[] };
        self.patch(ns, number, &patch, generation)
    }

    pub fn patch(
        &self,
        ns: &str,
        number: u64,
        patch: &Patch<'_>,
        generation: Option<&str>,
    ) -> Result<Receipt, String> {
        super::authority::ident(ns)?;
        if number == 0 {
            return Err("spec issue number is empty".into());
        }
        let retire = retires(patch.retire)?;
        if patch.files.is_empty() && retire.is_empty() {
            return Err("spec lodge requires at least one unit source or retirement".into());
        }
        let bundle = archive::layer(patch.files, !retire.is_empty())?;
        let generation = match generation {
            Some(value) => {
                seal::hex(value, "spec generation")?;
                value.to_string()
            }
            None if retire.is_empty() => bundle.digest.clone(),
            None => stamped(&bundle.digest, &retire),
        };
        let claim = Claim {
            ns,
            generation: &generation,
            bundle: &bundle,
        };
        let body = Seal::retired(&claim, number, &retire)?.encode()?;
        self.put(
            &seal::object(&bundle.digest),
            &bundle.bytes,
            "application/octet-stream",
        )?;
        let key = seal::issue(ns, number, &generation);
        self.put(&key, &body, "application/json")?;
        self.verify(&key, &body)?;
        self.verify(&seal::object(&bundle.digest), &bundle.bytes)?;
        Ok(Receipt {
            generation,
            digest: bundle.digest,
            key,
        })
    }

    pub fn standing(
        &self,
        ns: &str,
        origin: &str,
        version: &str,
    ) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let root = cache::home()?;
        let fetch = |url: &str| fetch(self.control, origin, url);
        let session = Session::new(origin, &root, &fetch);
        let query = Query {
            version: version.to_string(),
            issues: Vec::new(),
        };
        match session.load(ns, &query, true) {
            Ok(world) => Ok(world.files),
            Err(remote) => session
                .load(ns, &query, false)
                .map(|world| world.files)
                .map_err(|_| remote),
        }
    }

    pub fn publish(
        &self,
        ns: &str,
        prior: &str,
        snapshot: &Snapshot,
        audit: Option<&str>,
    ) -> Result<Receipt, String> {
        super::authority::ident(ns)?;
        let claim = Claim {
            ns,
            generation: &snapshot.bundle.digest,
            bundle: &snapshot.bundle,
        };
        let history = History {
            prior: Some(prior),
            audit,
            retired: &snapshot.retired,
        };
        let body = Seal::rolled(&claim, &snapshot.version, &history)?.encode()?;
        self.put(
            &seal::object(&snapshot.bundle.digest),
            &snapshot.bundle.bytes,
            "application/octet-stream",
        )?;
        let key = seal::baseline(ns, &snapshot.version);
        self.put(&key, &body, "application/json")?;
        Ok(Receipt {
            generation: snapshot.bundle.digest.clone(),
            digest: snapshot.bundle.digest.clone(),
            key,
        })
    }

    fn put(&self, key: &str, body: &[u8], media: &str) -> Result<(), String> {
        let policy = Policy {
            media,
            cache: "public, max-age=31536000, immutable",
        };
        match self.control.write(key, body, policy, Condition::Absent)? {
            Outcome::Held(()) => Ok(()),
            Outcome::Missing => Err(format!("spec object {key} was not stored")),
            Outcome::Stale => match self.control.read(key)? {
                Outcome::Held(payload) if payload.body == body => Ok(()),
                _ => Err(format!("immutable spec object {key} conflicts")),
            },
        }
    }

    fn verify(&self, key: &str, body: &[u8]) -> Result<(), String> {
        if self.read(key)? != body {
            return Err(format!("spec object {key} failed readback verification"));
        }
        Ok(())
    }

    fn read(&self, key: &str) -> Result<Vec<u8>, String> {
        match self.control.read(key)? {
            Outcome::Held(payload) => Ok(payload.body),
            _ => Err(format!("spec object {key} is missing")),
        }
    }
}

impl Request<'_> {
    pub fn ratchet(&self, publish: bool) -> Result<Snapshot, String> {
        let control = publish.then(Writer::open).transpose()?;
        self.run(control.as_ref())
    }

    pub fn run(&self, control: Option<&Control>) -> Result<Snapshot, String> {
        let root = cache::home()?;
        let query = Query {
            version: self.from.to_string(),
            issues: self.issues.to_vec(),
        };
        let held = match control {
            Some(control) => {
                let reader = |url: &str| fetch(control, self.authority, url);
                Session::new(self.authority, &root, &reader).sources(self.ns, &query, true)?
            }
            None => Session::new(self.authority, &root, super::session::TRANSPORT)
                .sources(self.ns, &query, false)?,
        };
        let layers = Layers {
            overlays: &held.overlays,
            issues: &held.issues,
            extra: self.extra,
        };
        let snapshot = held.baseline.merge(&layers, self.next)?;
        if let Some(control) = control {
            Writer::new(control).publish(self.ns, self.from, &snapshot, self.next.audit)?;
        }
        Ok(snapshot)
    }
}

fn retires(list: &[String]) -> Result<Vec<String>, String> {
    let mut held = BTreeSet::new();
    for path in list {
        archive::admit(path)?;
        if !held.insert(path.clone()) {
            return Err(format!("duplicate spec retire path: {path}"));
        }
    }
    Ok(held.into_iter().collect())
}

fn stamped(archive: &str, retire: &[String]) -> String {
    let mut text = format!("archive {archive}\n");
    for path in retire {
        text.push_str(&format!("retire {path}\n"));
    }
    super::digest(text.as_bytes())
}

fn fetch(control: &Control, origin: &str, url: &str) -> Result<Option<Vec<u8>>, String> {
    let prefix = format!("{}/", origin.trim_end_matches('/'));
    let key = url
        .strip_prefix(&prefix)
        .ok_or_else(|| format!("unexpected spec url: {url}"))?;
    match control.read(key)? {
        Outcome::Held(payload) => Ok(Some(payload.body)),
        Outcome::Missing => Ok(None),
        Outcome::Stale => Err(format!("spec object {key} is stale")),
    }
}

fn field(name: &str) -> Result<String, String> {
    let key = format!("PLUMB_SPECS_{name}");
    crate::config::value(&key).ok_or_else(|| format!("{key} is unset"))
}

fn secret() -> Result<String, String> {
    if let Some(held) = crate::config::value("PLUMB_SPECS_SECRET_ACCESS_KEY") {
        return Ok(held);
    }
    let path = crate::config::value("PLUMB_SPECS_SECRET_ACCESS_KEY_FILE")
        .ok_or("PLUMB_SPECS_SECRET_ACCESS_KEY is unset")?;
    std::fs::read_to_string(&path)
        .map(|held| held.trim().to_string())
        .map_err(|error| format!("cannot read the spec secret at {path}: {error}"))
}
