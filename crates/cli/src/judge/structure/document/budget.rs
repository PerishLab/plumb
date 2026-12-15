use super::{CHARTER, Mode, finding, rule};
use crate::judge::finding::Seed;
use plumb::snapshot::Entry;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::num::NonZeroUsize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ceiling {
    bytes: NonZeroUsize,
    lines: NonZeroUsize,
}

#[derive(Deserialize)]
#[serde(default)]
pub(super) struct Charter {
    enforcement: Mode,
    #[serde(rename = "max_bytes")]
    bytes: usize,
    #[serde(rename = "max_lines")]
    lines: usize,
    #[serde(default)]
    ratchet: BTreeMap<String, Ceiling>,
}

impl Default for Charter {
    fn default() -> Self {
        Self {
            enforcement: Mode::Strict,
            bytes: 8192,
            lines: 100,
            ratchet: BTreeMap::new(),
        }
    }
}

impl Charter {
    pub(super) fn judge(&self, body: &str, namespace: Option<&str>) -> Option<Seed> {
        let bytes = body.len();
        let lines = body.lines().count();
        if bytes <= self.bytes && lines <= self.lines {
            return None;
        }
        let mut evidence = format!(
            "{CHARTER} uses {bytes} B / {lines} lines, target {} B / {} lines",
            self.bytes, self.lines
        );
        let mut mode = self.enforcement;
        if let Some(ceiling) = namespace.and_then(|name| self.ratchet.get(name)) {
            evidence.push_str(&format!(
                ", ratchet ceiling {} B / {} lines",
                ceiling.bytes, ceiling.lines
            ));
            if bytes <= ceiling.bytes.get() && lines <= ceiling.lines.get() {
                mode = Mode::Transitional;
            }
        }
        Some(finding(mode, &rule::CHARTER, evidence))
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub(super) struct Skill {
    enforcement: Mode,
    #[serde(rename = "skill_max_bytes")]
    entry: usize,
    #[serde(rename = "reference_max_bytes")]
    reference: usize,
}

impl Default for Skill {
    fn default() -> Self {
        Self {
            enforcement: Mode::Strict,
            entry: 4096,
            reference: 12288,
        }
    }
}

impl Skill {
    fn limit(&self, path: &str) -> Option<usize> {
        let (parent, leaf) = path.rsplit_once('/')?;
        let root = parent.split('/').next()?;
        if root == "skills" && leaf == "SKILL.md" {
            return Some(self.entry);
        }
        (matches!(root, "skills" | "instances")
            && parent.ends_with("/references")
            && leaf.ends_with(".md"))
        .then_some(self.reference)
    }

    pub(super) fn judge(&self, entry: &Entry) -> Option<Seed> {
        let path = entry.path();
        let limit = self.limit(path)?;
        let bytes = entry.bytes().len();
        (bytes > limit).then(|| {
            finding(
                self.enforcement,
                &rule::SKILL,
                format!("{path} uses {bytes} B, limit {limit} B"),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Skill;

    #[test]
    fn paths() {
        let skill = Skill::default();
        assert_eq!(skill.limit("skills/a/b/SKILL.md"), Some(4096));
        assert_eq!(skill.limit("instances/references/a.md"), Some(12288));
        for path in [
            "SKILL.md",
            "instances/a/SKILL.md",
            "skills/a/notes.md",
            "skills/a/references/b/c.md",
            "other/references/a.md",
        ] {
            assert_eq!(skill.limit(path), None, "{path}");
        }
    }
}
