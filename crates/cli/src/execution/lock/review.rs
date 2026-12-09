use super::reference;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mode {
    Default,
    #[serde(rename = "all-features")]
    All,
}

impl Mode {
    pub fn all(self) -> bool {
        self == Self::All
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    #[serde(default)]
    pub enforce: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<String>>,
    pub features: Vec<Mode>,
    #[serde(default)]
    pub review: Vec<Review>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub reference: String,
    pub role: Role,
    pub protocol: String,
    pub hold: String,
    pub release: String,
    pub verification: String,
    pub evidence: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Role {
    Carrier,
    Interoperability,
    Compatibility,
}

impl Declaration {
    pub fn read(root: &Path) -> Result<Self, String> {
        Self::optional(root)?
            .ok_or_else(|| "lock check requires an explicit [guard.lock] declaration".into())
    }

    pub fn optional(root: &Path) -> Result<Option<Self>, String> {
        let Some(held) = Self::parse(root)? else {
            return Ok(None);
        };
        held.validate(root)?;
        Ok(Some(held))
    }

    pub fn enforced(root: &Path) -> Result<Option<Self>, String> {
        let Some(held) = Self::parse(root)? else {
            return Ok(None);
        };
        if !held.enforce {
            return Ok(None);
        }
        held.validate(root)?;
        Ok(Some(held))
    }

    fn parse(root: &Path) -> Result<Option<Self>, String> {
        let text = match std::fs::read_to_string(root.join("plumb.toml")) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        let document: toml::Table = text
            .parse()
            .map_err(|error| format!("invalid lock policy: {error}"))?;
        let Some(value) = document.get("guard").and_then(|value| value.get("lock")) else {
            return Ok(None);
        };
        let held: Self = value
            .clone()
            .try_into()
            .map_err(|error| format!("invalid guard.lock: {error}"))?;
        Ok(Some(held))
    }

    pub fn contains(&self, host: &str) -> bool {
        match (&self.target, &self.targets) {
            (Some(single), None) => single == host,
            (None, Some(many)) => many.iter().any(|value| value == host),
            _ => false,
        }
    }

    pub fn reviewed(&self, host: &str) -> BTreeSet<String> {
        self.review
            .iter()
            .filter(|review| match (&self.target, &review.target) {
                (Some(single), None) => single == host,
                (_, Some(value)) => value == host,
                (None, None) => false,
            })
            .map(|review| review.reference.clone())
            .collect()
    }

    fn hosts(&self) -> Result<Hosts<'_>, String> {
        match (&self.target, &self.targets) {
            (Some(single), None) => {
                if !triple(single) {
                    return Err("guard.lock target must be a nonempty trimmed target triple".into());
                }
                Ok(Hosts::One(single))
            }
            (None, Some(many)) => Ok(Hosts::Many(listed(many)?)),
            (Some(_), Some(_)) => Err("guard.lock cannot declare both target and targets".into()),
            (None, None) => Err("guard.lock needs either target or targets".into()),
        }
    }

    fn validate(&self, root: &Path) -> Result<(), String> {
        let hosts = self.hosts()?;
        if self.features.is_empty() {
            return Err("guard.lock needs at least one feature selection".into());
        }
        let unique: BTreeSet<_> = self.features.iter().collect();
        if unique.len() != self.features.len() {
            return Err("guard.lock repeats a feature selection".into());
        }
        let mut references = BTreeSet::new();
        for review in &self.review {
            if !hex(&review.reference) || !references.insert(&review.reference) {
                return Err("lock reviews need unique SHA-256 reference identities".into());
            }
            hosts.admit(review.target.as_deref())?;
            review.validate(root)?;
        }
        Ok(())
    }
}

enum Hosts<'a> {
    One(&'a str),
    Many(BTreeSet<&'a str>),
}

impl Hosts<'_> {
    fn admit(&self, target: Option<&str>) -> Result<(), String> {
        match (self, target) {
            (Self::One(_), None) => Ok(()),
            (Self::One(single), Some(value)) if value == *single => Ok(()),
            (Self::One(_), Some(_)) => {
                Err("lock review target must match declared guard.lock target".into())
            }
            (Self::Many(_), None) => Err(
                "lock review requires an explicit target when guard.lock declares targets".into(),
            ),
            (Self::Many(many), Some(value)) if many.contains(value) => Ok(()),
            (Self::Many(_), Some(_)) => {
                Err("lock review target is not declared in guard.lock targets".into())
            }
        }
    }
}

fn listed(many: &[String]) -> Result<BTreeSet<&str>, String> {
    if many.is_empty() {
        return Err("guard.lock targets must be nonempty".into());
    }
    let mut unique = BTreeSet::new();
    for value in many {
        if !triple(value) {
            return Err("guard.lock targets must contain nonempty trimmed target triples".into());
        }
        if !unique.insert(value.as_str()) {
            return Err("guard.lock repeats a target".into());
        }
    }
    Ok(unique)
}

fn triple(value: &str) -> bool {
    !value.is_empty() && value.trim() == value
}

impl Review {
    fn validate(&self, root: &Path) -> Result<(), String> {
        if [
            &self.protocol,
            &self.hold,
            &self.release,
            &self.verification,
        ]
        .iter()
        .any(|value| value.trim().is_empty())
            || self.evidence.is_empty()
        {
            return Err(
                "lock review needs protocol, hold, release, verification and source evidence"
                    .into(),
            );
        }
        for (name, expected) in &self.evidence {
            if Path::new(name)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
                || name.contains(['\\', '*', '?', '[', ']'])
                || !hex(expected)
            {
                return Err(
                    "lock review evidence needs exact relative files and SHA-256 digests".into(),
                );
            }
            let (actual, digest) = reference::file(root, name)?;
            if &actual != name || &digest != expected {
                return Err(format!(
                    "lock review evidence is stale or redirected: {name}"
                ));
            }
        }
        Ok(())
    }
}

fn hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
