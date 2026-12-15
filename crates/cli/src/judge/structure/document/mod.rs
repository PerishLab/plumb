mod budget;
mod charter;
mod index;

use crate::catalog::{model::Mechanism, rules::document as rule, set};
use crate::judge::finding::{Found, Seed};
use crate::shape::layout::Read;
use plumb::snapshot::{Entry, Snapshot};
use serde::Deserialize;
use std::path::Path;

const CHARTER: &str = "AGENTS.md";
const DESIGN: &str = "DESIGN.md";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Transitional,
    Strict,
}

#[derive(Deserialize)]
struct Policy {
    charter: Setting,
    #[serde(default, rename = "charter_budget")]
    limits: budget::Charter,
    #[serde(default, rename = "skill_budget")]
    skill: budget::Skill,
    whitelist: Setting,
    index: index::Index,
}

#[derive(Deserialize)]
struct Setting {
    enforcement: Mode,
}

pub(super) fn judge(read: &Read) -> Found {
    let Some(evidence) = &read.evidence else {
        return Vec::new();
    };
    match policy() {
        Ok(policy) => Tree::read(&evidence.snapshot).judge(&policy),
        Err(error) => vec![Seed::blind(&rule::SKELETON, error)],
    }
}

fn policy() -> Result<Policy, String> {
    set::read("document")?
        .try_into()
        .map_err(|error| format!("rules/atoms/document.toml: {error}"))
}

struct Tree<'a> {
    snapshot: &'a Snapshot,
    charter: Option<&'a Entry>,
    namespace: Option<String>,
}

impl<'a> Tree<'a> {
    fn read(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            charter: snapshot
                .entries()
                .iter()
                .find(|entry| entry.path() == CHARTER),
            namespace: index::namespace(snapshot.root()),
        }
    }

    fn judge(&self, policy: &Policy) -> Found {
        let body = self.charter.and_then(text);
        let charter = body.map(charter::Charter::read);
        let mut found = self.skeleton(charter.as_ref(), policy.charter.enforcement);
        if let Some(body) = body {
            found.extend(policy.limits.judge(body, self.namespace.as_deref()));
        }
        for entry in self
            .snapshot
            .entries()
            .iter()
            .filter(|entry| markdown(entry.path()))
        {
            found.extend(self.document(entry, charter.as_ref(), policy.whitelist.enforcement));
            found.extend(policy.skill.judge(entry));
        }
        found.extend(
            policy
                .index
                .judge(self.snapshot.root(), self.namespace.as_deref()),
        );
        found
    }

    fn skeleton(&self, charter: Option<&charter::Charter<'_>>, mode: Mode) -> Found {
        match charter {
            None => {
                let evidence = if self.charter.is_some() {
                    "root AGENTS.md must be a regular UTF-8 file"
                } else {
                    "root AGENTS.md is missing from tracked paths"
                };
                vec![finding(Mode::Strict, &rule::SKELETON, evidence)]
            }
            Some(charter) if !charter.valid() => vec![finding(
                mode,
                &rule::SKELETON,
                "root AGENTS.md needs one title and seven canonical, ordered, nonempty sections",
            )],
            Some(_) => Vec::new(),
        }
    }

    fn document(
        &self,
        entry: &Entry,
        charter: Option<&charter::Charter<'_>>,
        mode: Mode,
    ) -> Option<Seed> {
        let path = entry.path();
        let leaf = path.rsplit('/').next().unwrap_or(path);
        match path {
            CHARTER | "README.md" | "CREDITS.md" => None,
            DESIGN => design(entry, charter, mode),
            _ if leaf.eq_ignore_ascii_case(CHARTER) => Some(finding(
                Mode::Strict,
                &rule::SKELETON,
                format!("{path} is not the root AGENTS.md"),
            )),
            _ if banned(leaf) => Some(finding(
                Mode::Strict,
                &rule::WHITELIST,
                format!("{path} is a forbidden document"),
            )),
            _ if self.namespace.as_deref() == Some("magic")
                && charter.is_some_and(|charter| charter.cites(path) || charter.cites(leaf)) =>
            {
                None
            }
            _ if self.namespace.as_deref() == Some("workshop")
                && charter.is_some_and(|charter| admits(charter, path)) =>
            {
                None
            }
            _ => Some(finding(
                mode,
                &rule::WHITELIST,
                format!("{path} is outside the unstructured document whitelist"),
            )),
        }
    }
}

fn design(entry: &Entry, charter: Option<&charter::Charter<'_>>, mode: Mode) -> Option<Seed> {
    let Some(body) = text(entry) else {
        return Some(finding(
            Mode::Strict,
            &rule::WHITELIST,
            "DESIGN.md must be a regular UTF-8 file",
        ));
    };
    if let Some(heading) = charter::Charter::read(body).prohibited() {
        return Some(finding(
            Mode::Strict,
            &rule::WHITELIST,
            format!("DESIGN.md carries the prohibited heading {heading}"),
        ));
    }
    if charter.is_some_and(|charter| charter.cites(DESIGN)) {
        return None;
    }
    let mode = if charter.is_some_and(charter::Charter::authorities) {
        Mode::Strict
    } else {
        mode
    };
    Some(finding(
        mode,
        &rule::WHITELIST,
        "AGENTS.md must cite DESIGN.md under Authorities",
    ))
}

fn banned(leaf: &str) -> bool {
    ["ARCHITECTURE.md", "CLAUDE.md"]
        .iter()
        .any(|banned| leaf.eq_ignore_ascii_case(banned))
}

fn admits(charter: &charter::Charter<'_>, path: &str) -> bool {
    let Some((stem, name)) = [
        ("devices/", "devices"),
        ("instances/", "instances"),
        ("skills/workshop/", "skills/workshop"),
    ]
    .into_iter()
    .find(|(stem, _)| path.starts_with(*stem)) else {
        return false;
    };
    charter.cites(path) || charter.cites(stem) || charter.cites(name)
}

fn text(entry: &Entry) -> Option<&str> {
    matches!(entry.mode(), "100644" | "100755")
        .then(|| std::str::from_utf8(entry.bytes()).ok())
        .flatten()
}

pub(super) fn markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|suffix| suffix.to_str())
        .is_some_and(|suffix| {
            suffix.eq_ignore_ascii_case("md") || suffix.eq_ignore_ascii_case("markdown")
        })
}

fn finding(mode: Mode, rule: &'static Mechanism, evidence: impl std::fmt::Display) -> Seed {
    let evidence = format!("{evidence}; see: plumb cookbook {}", rule.0);
    match mode {
        Mode::Transitional => Seed::noted(rule, evidence),
        Mode::Strict => Seed::wrong(rule, evidence),
    }
}
