use super::session::{Bound, Fetch, Query};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub struct Manifest {
    identity: Identity,
    #[serde(default)]
    release: Release,
}

#[derive(Deserialize)]
struct Identity {
    ns: String,
}

#[derive(Default, Deserialize)]
struct Release {
    #[serde(default)]
    authority: String,
    #[serde(default)]
    specs: Option<Declaration>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Declaration {
    pub source: Option<String>,
    pub version: Option<String>,
    #[serde(default)]
    pub issues: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub ns: String,
    pub origin: String,
    pub release: Option<String>,
    pub version: Option<String>,
    pub issues: Vec<Bound>,
}

#[derive(Deserialize)]
struct Pointer {
    #[serde(default)]
    channel: Option<String>,
    #[serde(default, rename = "releaseVersion")]
    version: Option<String>,
}

impl Declaration {
    pub fn validate(&self, ns: &str) -> Result<(), String> {
        let name = Name::new(ns)?;
        if let Some(source) = &self.source {
            name.check(source)?;
        }
        if let Some(version) = &self.version {
            super::fold::version(version)?;
        }
        self.bound()?;
        Ok(())
    }

    pub fn bound(&self) -> Result<Vec<Bound>, String> {
        let mut bounds = Vec::with_capacity(self.issues.len());
        for (key, generation) in &self.issues {
            let number = key.parse::<u64>().map_err(|_| {
                format!("[release.specs.issues] key must be a positive decimal integer: {key}")
            })?;
            if number == 0 || number.to_string() != *key {
                return Err(format!(
                    "[release.specs.issues] key must be a positive decimal integer: {key}"
                ));
            }
            super::seal::hex(generation, "spec generation")?;
            bounds.push(Bound {
                number,
                generation: generation.clone(),
            });
        }
        bounds.sort_by_key(|bound| bound.number);
        Ok(bounds)
    }
}

impl Target {
    pub fn query(&self, fetch: Fetch<'_>) -> Result<Query, String> {
        let version = match &self.version {
            Some(version) => {
                super::fold::version(version)?;
                version.clone()
            }
            None => self.stable(fetch)?,
        };
        Ok(Query {
            version,
            issues: self.issues.clone(),
        })
    }

    fn stable(&self, fetch: Fetch<'_>) -> Result<String, String> {
        let base = self
            .release
            .as_deref()
            .ok_or("[release.specs] without version requires [release] authority")?;
        let authority = crate::seat::release::Authority::new(base)?;
        let url = authority.pointer("stable");
        let bytes =
            fetch(&url)?.ok_or_else(|| format!("stable release pointer {url} is missing"))?;
        let pointer: Pointer = serde_json::from_slice(&bytes)
            .map_err(|error| format!("cannot parse stable release pointer {url}: {error}"))?;
        if let Some(channel) = pointer.channel.as_deref()
            && channel != "stable"
        {
            return Err(format!(
                "stable release pointer {url} names channel {channel}"
            ));
        }
        let version = pointer
            .version
            .ok_or_else(|| format!("stable release pointer {url} names no releaseVersion"))?;
        super::fold::version(&version)?;
        Ok(version)
    }
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::admit(text)?;
        toml::from_str(text).map_err(|error| format!("cannot parse plumb.toml: {error}"))
    }

    pub fn admit(text: &str) -> Result<(), String> {
        let doc = text
            .parse::<toml::Table>()
            .map_err(|error| format!("cannot parse plumb.toml: {error}"))?;
        if doc
            .get("simplex")
            .and_then(toml::Value::as_table)
            .is_some_and(|table| table.contains_key("specs"))
        {
            return Err(
                "[simplex.specs] has been retired; use [release.specs]. Run plumb cookbook release.spec-declared"
                    .into(),
            );
        }
        Ok(())
    }

    pub fn namespace(&self) -> &str {
        &self.identity.ns
    }

    pub fn version(&self) -> Result<&str, String> {
        self.release
            .specs
            .as_ref()
            .and_then(|specs| specs.version.as_deref())
            .ok_or_else(|| "[release.specs] version is unset".into())
    }

    pub fn issues(&self) -> Result<Vec<Bound>, String> {
        match &self.release.specs {
            Some(specs) => specs.bound(),
            None => Ok(Vec::new()),
        }
    }

    pub(super) fn bucket(&self, explicit: Option<String>) -> Result<String, String> {
        if let Some(bucket) = explicit {
            return Ok(bucket);
        }
        let ns = self.namespace();
        let canonical = format!("https://specs.{ns}.perish.uk");
        Name::new(ns)?.check(&canonical)?;
        if self.origin() != Some(&canonical) {
            return Err(format!(
                "PLUMB_SPECS_BUCKET is unset and [release.specs] source must be {canonical}"
            ));
        }
        Ok(format!("perish-{ns}-specs"))
    }

    pub fn source(&self) -> Result<String, String> {
        Name::new(self.namespace())?.resolve(&self.release.authority, self.origin())
    }

    fn origin(&self) -> Option<&str> {
        self.release
            .specs
            .as_ref()
            .and_then(|specs| specs.source.as_deref())
    }
}

pub fn declare(text: &str) -> Result<Option<Target>, String> {
    let held = Manifest::parse(text)?;
    let Some(specs) = held.release.specs else {
        return Ok(None);
    };
    specs.validate(&held.identity.ns)?;
    let origin =
        Name::new(&held.identity.ns)?.resolve(&held.release.authority, specs.source.as_deref())?;
    let release = if held.release.authority.is_empty() {
        None
    } else {
        Some(
            crate::seat::release::Authority::new(&held.release.authority)?
                .base()
                .to_string(),
        )
    };
    let issues = specs.bound()?;
    Ok(Some(Target {
        ns: held.identity.ns,
        origin,
        release,
        version: specs.version,
        issues,
    }))
}

pub fn namespace(text: &str) -> Result<String, String> {
    Ok(Manifest::parse(text)?.identity.ns)
}

pub fn source(text: &str) -> Result<String, String> {
    Manifest::parse(text)?.source()
}

pub fn check(source: &str, ns: &str) -> Result<(), String> {
    Name::new(ns)?.check(source)
}

struct Name<'a>(&'a str);

impl<'a> Name<'a> {
    fn new(ns: &'a str) -> Result<Self, String> {
        let mut chars = ns.chars();
        let Some(first) = chars.next() else {
            return Err("spec namespace is empty".into());
        };
        let tail = |held: char| held.is_ascii_lowercase() || held.is_ascii_digit() || held == '-';
        if !first.is_ascii_lowercase() || !chars.all(tail) {
            return Err(format!("invalid spec namespace: {ns}"));
        }
        Ok(Self(ns))
    }

    fn resolve(&self, authority: &str, declared: Option<&str>) -> Result<String, String> {
        if let Some(declared) = declared {
            self.check(declared)?;
            return Ok(declared.to_string());
        }
        let derived = match self.domain(authority) {
            Some(domain) => format!("https://specs.{}.{domain}", self.0),
            None => format!("https://specs.{}.perish.uk", self.0),
        };
        self.check(&derived)?;
        Ok(derived)
    }

    fn check(&self, source: &str) -> Result<(), String> {
        if source.ends_with('/') || source.contains(['?', '#', ' ']) {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        }
        if source.chars().any(char::is_whitespace) {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        }
        let Some(host) = source.strip_prefix("https://") else {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        };
        if host.is_empty() || host.contains(['/', ':', '@']) {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        }
        let prefix = format!("specs.{}.", self.0);
        let Some(domain) = host.strip_prefix(&prefix) else {
            return Err(format!(
                "spec authority must name specs.{}: {source}",
                self.0
            ));
        };
        if !domain.contains('.') || !domain.split('.').all(label) {
            return Err(format!("spec authority must name a domain: {source}"));
        }
        Ok(())
    }

    fn domain<'b>(&self, authority: &'b str) -> Option<&'b str> {
        let host = authority.strip_prefix("https://")?;
        if host.is_empty() || host.contains(['/', ':', '@', '?', '#']) {
            return None;
        }
        let prefix = format!("releases.{}.", self.0);
        let domain = host.strip_prefix(&prefix)?;
        if !domain.contains('.') || !domain.split('.').all(label) {
            return None;
        }
        Some(domain)
    }
}

fn label(part: &str) -> bool {
    if part.is_empty() || part.starts_with('-') || part.ends_with('-') {
        return false;
    }
    part.chars()
        .all(|held| held.is_ascii_lowercase() || held.is_ascii_digit() || held == '-')
}

#[cfg(feature = "depot")]
pub(super) fn ident(ns: &str) -> Result<(), String> {
    Name::new(ns).map(|_| ())
}
