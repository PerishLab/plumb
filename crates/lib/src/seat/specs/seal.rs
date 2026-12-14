use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use super::archive;
use super::digest;

pub const SCHEMA: &str = "specs.seal/v1";

pub struct Claim<'a> {
    pub ns: &'a str,
    pub generation: &'a str,
    pub bundle: &'a super::archive::Bundle,
}

pub struct History<'a> {
    pub prior: Option<&'a str>,
    pub audit: Option<&'a str>,
    pub retired: &'a [String],
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Folded {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub path: String,
    pub digest: String,
    pub size: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Seal {
    pub schema: String,
    pub kind: String,
    pub ns: String,
    pub digest: String,
    pub size: u64,
    pub members: Vec<Member>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retire: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folded: Option<Folded>,
}

impl Seal {
    pub fn issue(claim: &Claim<'_>, number: u64) -> Result<Self, String> {
        Self::retired(claim, number, &[])
    }

    pub fn retired(claim: &Claim<'_>, number: u64, retire: &[String]) -> Result<Self, String> {
        claim.seal(&Face {
            kind: "issue",
            retire,
            issue: Some(number),
            version: None,
            sequence: None,
            prior: None,
            audit: None,
            folded: None,
        })
    }

    pub fn overlay(
        claim: &Claim<'_>,
        number: u64,
        sequence: u64,
        version: &str,
    ) -> Result<Self, String> {
        claim.seal(&Face {
            kind: "overlay",
            retire: &[],
            issue: Some(number),
            version: Some(version),
            sequence: Some(sequence),
            prior: None,
            audit: None,
            folded: None,
        })
    }

    pub fn baseline(
        claim: &Claim<'_>,
        version: &str,
        prior: Option<&str>,
        audit: Option<&str>,
    ) -> Result<Self, String> {
        Self::rolled(
            claim,
            version,
            &History {
                prior,
                audit,
                retired: &[],
            },
        )
    }

    pub fn rolled(claim: &Claim<'_>, version: &str, history: &History<'_>) -> Result<Self, String> {
        let folded = (!history.retired.is_empty()).then(|| Folded {
            retired: history.retired.to_vec(),
        });
        claim.seal(&Face {
            kind: "baseline",
            retire: &[],
            issue: None,
            version: Some(version),
            sequence: None,
            prior: history.prior,
            audit: history.audit,
            folded,
        })
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let seal: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("cannot parse spec seal: {error}"))?;
        let generation = seal
            .generation
            .clone()
            .ok_or("spec seal names no generation")?;
        seal.validate(&generation)?;
        Ok(seal)
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let generation = self
            .generation
            .as_deref()
            .ok_or("spec seal names no generation")?;
        self.validate(generation)?;
        serde_json::to_vec(self).map_err(|error| format!("cannot encode spec seal: {error}"))
    }

    pub fn bind(&self, files: &std::collections::BTreeMap<String, Vec<u8>>) -> Result<(), String> {
        if files.len() != self.members.len() {
            return Err("spec seal does not bind its archive".into());
        }
        for member in &self.members {
            let body = files
                .get(&member.path)
                .ok_or_else(|| format!("spec seal does not bind {}", member.path))?;
            if digest(body) != member.digest || body.len() as u64 != member.size {
                return Err(format!("spec digest mismatch at {}", member.path));
            }
        }
        Ok(())
    }

    fn validate(&self, generation: &str) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("spec seal schema {} is not {SCHEMA}", self.schema));
        }
        hex(&self.digest, "spec digest")?;
        hex(generation, "spec generation")?;
        if self.generation.as_deref() != Some(generation) {
            return Err("spec seal generation does not match".into());
        }
        if self.members.is_empty() && self.retire.is_empty() {
            return Err("spec seal names no unit source".into());
        }
        let mut prior = "";
        let mut held = BTreeSet::new();
        for member in &self.members {
            archive::admit(&member.path)?;
            hex(&member.digest, "spec member digest")?;
            if member.path.as_str() <= prior {
                return Err("spec seal members are not ordered".into());
            }
            held.insert(member.path.as_str());
            prior = member.path.as_str();
        }
        paths(&self.retire, &held, "spec seal retire")?;
        match self.kind.as_str() {
            "issue" => {
                if self.issue.filter(|number| *number > 0).is_none()
                    || self.sequence.is_some()
                    || self.folded.is_some()
                {
                    return Err("spec issue seal is incomplete".into());
                }
            }
            "overlay" => {
                if self.issue.filter(|number| *number > 0).is_none() || self.folded.is_some() {
                    return Err("spec overlay seal is incomplete".into());
                }
                if self.sequence.filter(|number| *number > 0).is_none() {
                    return Err("spec overlay seal is incomplete".into());
                }
                let version = self
                    .version
                    .as_deref()
                    .ok_or("spec overlay seal names no baseline")?;
                super::fold::version(version)?;
            }
            "baseline" => {
                if self.members.is_empty() {
                    return Err("spec baseline seal names no unit source".into());
                }
                if !self.retire.is_empty() {
                    return Err("spec baseline seal cannot carry retirements".into());
                }
                if self.version.as_deref().is_none()
                    || self.issue.is_some()
                    || self.sequence.is_some()
                {
                    return Err("spec baseline seal is incomplete".into());
                }
                if let Some(folded) = &self.folded {
                    paths(&folded.retired, &held, "spec baseline folded.retired")?;
                    if !folded.retired.is_empty()
                        && self
                            .audit
                            .as_deref()
                            .map(str::trim)
                            .filter(|text| !text.is_empty())
                            .is_none()
                    {
                        return Err(
                            "spec baseline folded retirement requires an audit record".into()
                        );
                    }
                }
            }
            _ => return Err(format!("unknown spec seal kind {}", self.kind)),
        }
        Ok(())
    }
}

fn paths(list: &[String], members: &BTreeSet<&str>, label: &str) -> Result<(), String> {
    let mut prior = "";
    for path in list {
        archive::admit(path)?;
        if path.as_str() <= prior {
            return Err(format!("{label} paths are not ordered"));
        }
        if members.contains(path.as_str()) {
            return Err(format!("spec seal cannot both include and retire {path}"));
        }
        prior = path.as_str();
    }
    Ok(())
}

struct Face<'a> {
    kind: &'a str,
    retire: &'a [String],
    issue: Option<u64>,
    version: Option<&'a str>,
    sequence: Option<u64>,
    prior: Option<&'a str>,
    audit: Option<&'a str>,
    folded: Option<Folded>,
}

impl Claim<'_> {
    fn seal(&self, face: &Face<'_>) -> Result<Seal, String> {
        let generation = if face.kind == "baseline" {
            self.bundle.digest.clone()
        } else {
            self.generation.to_string()
        };
        let seal = Seal {
            schema: SCHEMA.into(),
            kind: face.kind.into(),
            ns: self.ns.into(),
            digest: self.bundle.digest.clone(),
            size: self.bundle.bytes.len() as u64,
            members: self.bundle.members.clone(),
            retire: face.retire.to_vec(),
            issue: face.issue,
            generation: Some(generation.clone()),
            version: face.version.map(str::to_string),
            sequence: face.sequence,
            prior: face.prior.map(str::to_string),
            audit: face.audit.map(str::to_string),
            folded: face.folded.clone(),
        };
        seal.validate(&generation)?;
        Ok(seal)
    }
}

pub(super) fn hex(value: &str, name: &str) -> Result<(), String> {
    if value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Ok(());
    }
    Err(format!("{name} is not a lowercase sha256 digest: {value}"))
}

pub(super) fn object(digest: &str) -> String {
    format!("v1/objects/{digest}")
}

pub(super) fn issue(ns: &str, number: u64, generation: &str) -> String {
    format!("v1/{ns}/issues/{number}/{generation}.json")
}

pub(super) fn overlay(ns: &str, version: &str, sequence: u64) -> String {
    format!("v1/{ns}/overlays/{version}/{sequence}.json")
}

pub(super) fn baseline(ns: &str, version: &str) -> String {
    format!("v1/{ns}/baselines/{version}.json")
}
