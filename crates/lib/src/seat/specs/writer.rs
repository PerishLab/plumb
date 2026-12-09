use std::collections::BTreeMap;

use super::archive;
use super::cache;
use super::digest;
use super::fold::{Baseline, Next, Snapshot};
use super::seal::{self, Claim, Seal};
use super::session::Session;
use crate::seat::bucket::{Condition, Control, Outcome, Policy};

#[derive(Clone, Debug)]
pub struct Receipt {
    pub generation: String,
    pub digest: String,
    pub key: String,
}

pub struct Writer<'a> {
    control: &'a Control,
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
    pub next: &'a Next<'a>,
}

impl<'a> Writer<'a> {
    pub fn new(control: &'a Control) -> Self {
        Self { control }
    }

    pub fn open() -> Result<Control, String> {
        Control::new(
            field("ACCESS_KEY_ID")?,
            secret()?,
            field("BUCKET")?,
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
        super::authority::ident(ns)?;
        if number == 0 {
            return Err("spec issue number is empty".into());
        }
        let bundle = archive::pack(files)?;
        let generation = match generation {
            Some(value) => {
                seal::hex(value, "spec generation")?;
                value.to_string()
            }
            None => bundle.digest.clone(),
        };
        let claim = Claim {
            ns,
            generation: &generation,
            bundle: &bundle,
        };
        let body = Seal::issue(&claim, number)?.encode()?;
        self.put(
            &seal::object(&bundle.digest),
            &bundle.bytes,
            "application/octet-stream",
        )?;
        let key = seal::issue(ns, number, &generation);
        self.put(&key, &body, "application/json")?;
        Ok(Receipt {
            generation,
            digest: bundle.digest,
            key,
        })
    }

    pub fn merge(&self, ns: &str, binding: &Binding<'_>) -> Result<Receipt, String> {
        super::authority::ident(ns)?;
        seal::hex(binding.generation, "spec generation")?;
        super::fold::version(binding.version)?;
        if binding.number == 0 || binding.sequence == 0 {
            return Err("spec overlay sequence is empty".into());
        }
        self.prior(ns, binding.version, binding.sequence)?;
        let issue = seal::issue(ns, binding.number, binding.generation);
        let payload = self.read(&issue)?;
        let mut seal = Seal::parse(&payload)?;
        if seal.kind != "issue" || seal.ns != ns {
            return Err("spec issue seal does not match".into());
        }
        if seal.issue != Some(binding.number)
            || seal.generation.as_deref() != Some(binding.generation)
        {
            return Err("spec issue seal does not match".into());
        }
        let archived = self.read(&seal::object(&seal.digest))?;
        if digest(&archived) != seal.digest || archived.len() as u64 != seal.size {
            return Err("spec digest mismatch".into());
        }
        seal.kind = "overlay".into();
        seal.sequence = Some(binding.sequence);
        seal.version = Some(binding.version.to_string());
        let body = seal.encode()?;
        let key = seal::overlay(ns, binding.version, binding.sequence);
        self.put(&key, &body, "application/json")?;
        Ok(Receipt {
            generation: binding.generation.to_string(),
            digest: digest(&archived),
            key,
        })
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
        let body = Seal::baseline(&claim, &snapshot.version, Some(prior), audit)?.encode()?;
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

    fn prior(&self, ns: &str, version: &str, sequence: u64) -> Result<(), String> {
        let Some(previous) = sequence.checked_sub(1).filter(|held| *held > 0) else {
            return Ok(());
        };
        let key = seal::overlay(ns, version, previous);
        let payload = self.read(&key)?;
        let seal = Seal::parse(&payload)?;
        if seal.kind != "overlay" || seal.ns != ns {
            return Err(format!("spec overlay {previous} does not match"));
        }
        if seal.sequence != Some(previous) || seal.version.as_deref() != Some(version) {
            return Err(format!("spec overlay {previous} does not match"));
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
        let root = cache::home()?;
        let held = Session::new(self.authority, &root, super::session::TRANSPORT)
            .material(self.ns, self.from, true)?;
        let origin = Baseline {
            version: held.version,
            files: held.files,
        };
        let snapshot = origin.fold(&held.overlays, self.next)?;
        if publish {
            Writer::new(&Writer::open()?).publish(
                self.ns,
                self.from,
                &snapshot,
                self.next.audit,
            )?;
        }
        Ok(snapshot)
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
