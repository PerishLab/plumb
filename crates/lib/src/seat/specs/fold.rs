use std::collections::{BTreeMap, BTreeSet};

use super::archive::{self, Bundle};
use super::world;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub version: String,
    pub files: BTreeMap<String, Vec<u8>>,
    pub bundle: Bundle,
    pub retired: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Generation {
    pub files: BTreeMap<String, Vec<u8>>,
    pub retire: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Slot {
    pub number: u64,
    pub files: BTreeMap<String, Vec<u8>>,
    pub retire: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Baseline {
    pub version: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

pub struct Layers<'a> {
    pub overlays: &'a [Generation],
    pub issues: &'a [Slot],
    pub extra: &'a [Generation],
}

pub struct Next<'a> {
    pub version: &'a str,
    pub audit: Option<&'a str>,
    pub retire: &'a [String],
}

impl Baseline {
    pub fn fold(&self, overlays: &[Generation], next: &Next<'_>) -> Result<Snapshot, String> {
        self.combine(overlays, &[], next)
    }

    pub fn combine(
        &self,
        overlays: &[Generation],
        issues: &[Slot],
        next: &Next<'_>,
    ) -> Result<Snapshot, String> {
        let layers = Layers {
            overlays,
            issues,
            extra: &[],
        };
        self.merge(&layers, next)
    }

    pub fn merge(&self, layers: &Layers<'_>, next: &Next<'_>) -> Result<Snapshot, String> {
        let from = marker(&self.version)?;
        let to = marker(next.version)?;
        let step = if patched(&from, &to) {
            Step::Patch
        } else if minored(&from, &to) || majored(&from, &to) {
            Step::Rollover
        } else {
            return Err(format!(
                "spec version {} does not follow {}",
                next.version, self.version
            ));
        };
        let plan = Plan { layers, next, step };
        self.finish(&plan)
    }

    fn finish(&self, plan: &Plan<'_>) -> Result<Snapshot, String> {
        let mut held = self.files.clone();
        let mut retired = BTreeSet::new();
        let mut retiring = !plan.next.retire.is_empty();
        overlay(plan.layers.overlays, &mut held, &mut retired, &mut retiring)?;
        slots(plan.layers.issues, &mut held, &mut retired, &mut retiring)?;
        overlay(plan.layers.extra, &mut held, &mut retired, &mut retiring)?;
        for path in plan.next.retire {
            archive::admit(path)?;
            if !retired.contains(path) {
                if held.remove(path).is_none() {
                    return Err(format!("spec rollover cannot retire {path}"));
                }
                retired.insert(path.clone());
            }
        }
        match plan.step {
            Step::Patch => {
                if retiring || !retired.is_empty() {
                    return Err("patch spec fold forbids retiring paths".into());
                }
                if plan.next.audit.is_some() {
                    return Err("patch spec fold rejects an audit record".into());
                }
                for path in self.files.keys() {
                    if !held.contains_key(path) {
                        return Err(format!("spec fold dropped {path}"));
                    }
                }
            }
            Step::Rollover => {
                audited(plan.next.audit)?;
            }
        }
        let bundle = archive::pack(&held)?;
        Ok(Snapshot {
            version: plan.next.version.into(),
            files: held,
            bundle,
            retired: retired.into_iter().collect(),
        })
    }
}

#[derive(Clone, Copy)]
enum Step {
    Patch,
    Rollover,
}

struct Plan<'a> {
    layers: &'a Layers<'a>,
    next: &'a Next<'a>,
    step: Step,
}

fn overlay(
    list: &[Generation],
    held: &mut BTreeMap<String, Vec<u8>>,
    retired: &mut BTreeSet<String>,
    retiring: &mut bool,
) -> Result<(), String> {
    for item in list {
        if !item.retire.is_empty() {
            *retiring = true;
        }
        for path in &item.retire {
            archive::admit(path)?;
            if held.remove(path).is_none() {
                return Err(format!("spec rollover cannot retire {path}"));
            }
            retired.insert(path.clone());
        }
        for (path, body) in &item.files {
            archive::admit(path)?;
            retired.remove(path);
            held.insert(path.clone(), body.clone());
        }
    }
    Ok(())
}

fn slots(
    issues: &[Slot],
    held: &mut BTreeMap<String, Vec<u8>>,
    retired: &mut BTreeSet<String>,
    retiring: &mut bool,
) -> Result<(), String> {
    let mut ordered: Vec<&Slot> = issues.iter().collect();
    ordered.sort_by_key(|slot| slot.number);
    for pair in ordered.windows(2) {
        if pair[0].number == pair[1].number {
            return Err(format!("duplicate spec issue #{}", pair[0].number));
        }
    }
    let mut touched = BTreeMap::new();
    for slot in ordered {
        if !slot.retire.is_empty() {
            *retiring = true;
        }
        for path in &slot.retire {
            if slot.files.contains_key(path) {
                return Err(format!(
                    "spec issue #{} cannot both include and retire {path}",
                    slot.number
                ));
            }
        }
        world::touch(&mut touched, slot.number, &slot.files, &slot.retire)?;
        let label = format!("spec issue #{}", slot.number);
        world::apply(held, &slot.files, &slot.retire, &label)?;
        for path in &slot.retire {
            retired.insert(path.clone());
        }
        for path in slot.files.keys() {
            retired.remove(path);
        }
    }
    Ok(())
}

fn audited(audit: Option<&str>) -> Result<(), String> {
    match audit.map(str::trim).filter(|text| !text.is_empty()) {
        Some(_) => Ok(()),
        None => Err("spec rollover requires an audit record".into()),
    }
}

fn minored(from: &semver::Version, to: &semver::Version) -> bool {
    to.minor == from.minor + 1 && to.patch == 0 && to.major == from.major
}

fn majored(from: &semver::Version, to: &semver::Version) -> bool {
    to.major == from.major + 1 && to.minor == 0 && to.patch == 0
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
                    retire: Vec::new(),
                }],
                &forward,
            )
            .expect("fold");
        let second = origin
            .fold(
                &[Generation {
                    files: overlay,
                    retire: Vec::new(),
                }],
                &forward,
            )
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
