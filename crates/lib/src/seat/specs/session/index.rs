use super::{Bound, Material, Mode, Query, Session, World, cache, fold, seal, world};
use crate::seat::specs::authority::{Target, check};
use crate::seat::specs::digest;

#[derive(serde::Serialize, serde::Deserialize)]
struct Index {
    schema: String,
    origin: String,
    digest: String,
    keys: Vec<String>,
    tip: u64,
}

impl Session<'_> {
    pub fn declared(
        &self,
        target: &Target,
        issue: Option<Bound>,
        refresh: bool,
    ) -> Result<(Query, World), String> {
        check(self.authority, &target.ns)?;
        if target.origin != self.authority {
            return Err("declared spec cache origin mismatch".into());
        }
        let pointer = target
            .release
            .as_ref()
            .filter(|_| target.version.is_none())
            .map(|release| {
                let key =
                    digest(format!("{release}\n{}\n{}", self.authority, target.ns).as_bytes());
                cache::index(self.root, &format!("stable/{key}"))
            })
            .transpose()?;
        let cached = match &pointer {
            Some(path) if !refresh => cache::read(path)?,
            _ => None,
        };
        let mut query = if let Some(bytes) = cached {
            let version = String::from_utf8(bytes)
                .map_err(|_| "cached spec baseline version is not UTF-8")?;
            Query {
                version,
                issue: target.issue.clone(),
            }
        } else {
            target.query(self.fetch)?
        };
        if issue.is_some() {
            query.issue = issue;
        }
        let world = self.load(&target.ns, &query, refresh)?;
        if let Some(path) = pointer {
            cache::replace(&path, query.version.as_bytes())?;
        }
        Ok((query, world))
    }

    pub(super) fn open(&self, ns: &str, query: &Query, refresh: bool) -> Result<Material, String> {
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
        let session = Self {
            mode: if refresh { Mode::Refresh } else { Mode::Fill },
            ..*self
        };
        let (material, mut keys, tip) = session.gather(ns, query, None)?;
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

    pub(super) fn origin(&self) -> String {
        digest(self.authority.as_bytes())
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
        if !(1..=100_000).contains(&held.tip) {
            return Err("spec cache overlay tip is invalid".into());
        }
        let session = Session {
            authority: self.authority,
            root: self.root,
            fetch: self.fetch,
            mode: Mode::Local,
        };
        let (material, mut keys, _) = session.gather(ns, query, Some(held.tip))?;
        keys.sort();
        keys.dedup();
        if material.world.digest != held.digest || keys != held.keys {
            return Err("spec cache digest mismatch".into());
        }
        Ok(material)
    }
}

#[cfg(feature = "depot")]
impl Target {
    pub fn pull(&self, issue: Option<Bound>, refresh: bool) -> Result<World, String> {
        let root = cache::home()?;
        Session::new(&self.origin, &root, super::TRANSPORT)
            .declared(self, issue, refresh)
            .map(|(_, world)| world)
    }
}
