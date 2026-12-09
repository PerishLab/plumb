use super::session::{Bound, Fetch, Query};
use serde::Deserialize;

#[derive(Deserialize)]
struct File {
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
    pub issue: Option<u64>,
    pub generation: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub ns: String,
    pub origin: String,
    pub release: Option<String>,
    pub version: Option<String>,
    pub issue: Option<Bound>,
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

    pub fn bound(&self) -> Result<Option<Bound>, String> {
        match (self.issue, self.generation.as_deref()) {
            (None, None) => Ok(None),
            (Some(_), None) | (None, Some(_)) => {
                Err("[release.specs] issue and generation must be declared together".into())
            }
            (Some(0), Some(_)) => Err("[release.specs] issue must be positive".into()),
            (Some(number), Some(generation)) => {
                super::seal::hex(generation, "spec generation")?;
                Ok(Some(Bound {
                    number,
                    generation: generation.to_string(),
                }))
            }
        }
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
            issue: self.issue.clone(),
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

impl File {
    fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| format!("cannot parse plumb.toml: {error}"))
    }
}

pub fn declare(text: &str) -> Result<Option<Target>, String> {
    let held = File::parse(text)?;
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
    let issue = specs.bound()?;
    Ok(Some(Target {
        ns: held.identity.ns,
        origin,
        release,
        version: specs.version,
        issue,
    }))
}

pub fn namespace(text: &str) -> Result<String, String> {
    Ok(File::parse(text)?.identity.ns)
}

pub fn source(text: &str) -> Result<String, String> {
    let held = File::parse(text)?;
    let declared = held.release.specs.and_then(|specs| specs.source);
    Name::new(&held.identity.ns)?.resolve(&held.release.authority, declared.as_deref())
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
