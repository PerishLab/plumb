use std::collections::{BTreeMap, BTreeSet};

use super::archive::{self, Bundle};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub version: String,
    pub files: BTreeMap<String, Vec<u8>>,
    pub bundle: Bundle,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Generation {
    pub files: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Baseline {
    pub version: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

pub struct Next<'a> {
    pub version: &'a str,
    pub audit: Option<&'a str>,
    pub retire: &'a [String],
}

impl Baseline {
    pub fn fold(&self, overlays: &[Generation], next: &Next<'_>) -> Result<Snapshot, String> {
        let from = marker(&self.version)?;
        let to = marker(next.version)?;
        if stepped(&from, &to) {
            audited(next.audit)?;
            return finish(self, overlays, next);
        }
        if patched(&from, &to) {
            if next.audit.is_some() || !next.retire.is_empty() {
                return Err("patch spec fold rejects an audit record".into());
            }
            return finish(self, overlays, next);
        }
        Err(format!(
            "spec version {} does not follow {}",
            next.version, self.version
        ))
    }
}

fn finish(base: &Baseline, overlays: &[Generation], next: &Next<'_>) -> Result<Snapshot, String> {
    let mut held = base.files.clone();
    for overlay in overlays {
        for (path, body) in &overlay.files {
            archive::admit(path)?;
            held.insert(path.clone(), body.clone());
        }
    }
    if next.retire.is_empty() {
        for path in base.files.keys() {
            if !held.contains_key(path) {
                return Err(format!("spec fold dropped {path}"));
            }
        }
    } else {
        let retire = next.retire.iter().cloned().collect::<BTreeSet<_>>();
        for path in &retire {
            if held.remove(path).is_none() {
                return Err(format!("spec rollover cannot retire {path}"));
            }
        }
    }
    let bundle = archive::pack(&held)?;
    Ok(Snapshot {
        version: next.version.into(),
        files: held,
        bundle,
    })
}

fn audited(audit: Option<&str>) -> Result<(), String> {
    match audit.map(str::trim).filter(|text| !text.is_empty()) {
        Some(_) => Ok(()),
        None => Err("minor spec rollover requires an audit record".into()),
    }
}

fn stepped(from: &semver::Version, to: &semver::Version) -> bool {
    to.minor == from.minor + 1 && to.patch == 0 && to.major == from.major
}

fn patched(from: &semver::Version, to: &semver::Version) -> bool {
    to.major == from.major && to.minor == from.minor && to.patch == from.patch + 1
}

pub(super) fn version(raw: &str) -> Result<(), String> {
    marker(raw).map(|_| ())
}

fn marker(raw: &str) -> Result<semver::Version, String> {
    let body = raw
        .strip_prefix('v')
        .ok_or_else(|| format!("spec version must begin with v: {raw}"))?;
    let parsed = semver::Version::parse(body)
        .map_err(|error| format!("cannot parse spec version {raw}: {error}"))?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return Err(format!("spec version {raw} is not a stable marker"));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::{Baseline, Generation, Next};
    use std::collections::BTreeMap;

    fn file(text: &str) -> Vec<u8> {
        text.as_bytes().to_vec()
    }

    fn base() -> BTreeMap<String, Vec<u8>> {
        let mut held = BTreeMap::new();
        held.insert("unit/mark.sx".into(), file("one\n"));
        held.insert("unit/keep.sx".into(), file("keep\n"));
        held
    }

    #[test]
    fn patch() {
        let mut overlay = BTreeMap::new();
        overlay.insert("unit/mark.sx".into(), file("two\n"));
        overlay.insert("unit/next.sx".into(), file("next\n"));
        let origin = Baseline {
            version: "v1.2.3".into(),
            files: base(),
        };
        let forward = Next {
            version: "v1.2.4",
            audit: None,
            retire: &[],
        };
        let first = origin
            .fold(
                &[Generation {
                    files: overlay.clone(),
                }],
                &forward,
            )
            .expect("fold");
        let second = origin
            .fold(&[Generation { files: overlay }], &forward)
            .expect("repeat");
        assert_eq!(first.bundle.digest, second.bundle.digest);
        assert_eq!(first.files.get("unit/mark.sx").expect("mark"), b"two\n");
        assert_eq!(first.files.get("unit/next.sx").expect("next"), b"next\n");
        let audited = Next {
            version: "v1.2.4",
            audit: Some("audit"),
            retire: &[],
        };
        assert!(origin.fold(&[], &audited).is_err());
        let skipped = Next {
            version: "v1.3.0",
            audit: None,
            retire: &[],
        };
        assert!(origin.fold(&[], &skipped).is_err());
    }

    #[test]
    fn minor() {
        let retired = vec!["unit/keep.sx".to_string()];
        let origin = Baseline {
            version: "v1.2.3".into(),
            files: base(),
        };
        let rolled = Next {
            version: "v1.3.0",
            audit: Some("contract"),
            retire: &retired,
        };
        let folded = origin.fold(&[], &rolled).expect("rollover");
        assert!(!folded.files.contains_key("unit/keep.sx"));
        assert!(folded.files.contains_key("unit/mark.sx"));
        let blank = Next {
            version: "v1.3.0",
            audit: Some("  "),
            retire: &retired,
        };
        assert!(origin.fold(&[], &blank).is_err());
        let patch = Next {
            version: "v1.2.4",
            audit: None,
            retire: &retired,
        };
        assert!(origin.fold(&[], &patch).is_err());
    }
}
