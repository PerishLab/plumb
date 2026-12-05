use super::finding::{Found, blind, unknown, wrong};
use super::text::COMPONENTS;
use crate::catalog::rules::structure as rule;
use crate::catalog::set;
use crate::shape;
use std::collections::BTreeSet;

mod collaboration;
mod document;
mod family;
pub(crate) mod layout;
mod policy;
mod release;
mod script;

pub fn judge(held: &shape::Shape) -> Found {
    Structure(held).judge()
}

struct Structure<'a>(&'a shape::Shape);

impl Structure<'_> {
    fn judge(&self) -> Found {
        let held = self.0;
        let mut found = Found::new();
        found.extend(collaboration::judge(&held.layout));
        if let Some(why) = &held.seal {
            found.push(blind(&rule::ECTROPY_POLICY_PRESENT, why.clone()));
        } else if held.custody && !held.laws {
            found.push(wrong(&rule::ECTROPY_POLICY_PRESENT, "no ectropy.toml"));
        }
        if let Some(name) = &held.mint {
            found.push(wrong(
                &rule::PACKAGE_UNDER_PACKAGES,
                format!("publishable package {name} at the root, not under packages/"),
            ));
        }
        for (dir, name) in &held.packages {
            let last = name.rsplit('/').next().unwrap_or(name);
            if last != dir {
                found.push(wrong(
                    &rule::PACKAGE_DIRECTORY_NAME,
                    format!(
                        "package {name} sits in packages/{dir}, the directory must match the name"
                    ),
                ));
            }
        }
        if held.components {
            found.push(wrong(&rule::RESERVED_COMPONENTS_SEAT, COMPONENTS));
        }
        if let Some(why) = &held.unread {
            found.push(blind(&rule::ECTROPY_POLICY_READABLE, why.clone()));
        } else if let Some(policy) = &held.policy {
            found.extend(policy::judge(policy));
        }
        if self.declared() {
            found.extend(layout::judge(&held.layout));
            found.extend(document::judge(&held.layout));
        } else {
            for name in &held.dirs {
                if !set::current().dirs.contains(name) {
                    found.push(unknown(
                        &rule::KNOWN_DIRECTORY,
                        format!("directory {name} has no shadow in the skeleton"),
                    ));
                }
            }
        }
        found.extend(release::judge(held));
        found.extend(script::judge(&held.script));
        if let Err(why) = &held.preview {
            found.push(wrong(&rule::PREVIEW, why));
        }
        if let Err(why) = &held.qualification {
            found.push(wrong(&rule::STATIC, why));
        }
        if let Some(Err(why)) = &held.declared {
            found.push(wrong(&rule::WINDTUN, why));
        }
        self.matched(&mut found);
        self.anchored(&mut found);
        self.prefixed(&mut found);
        for name in &held.lanes {
            if !set::current().lanes.contains(name) {
                found.push(unknown(
                    &rule::KNOWN_WORKFLOW,
                    format!("workflow {name} has no shadow in the skeleton"),
                ));
            }
        }
        found
    }

    fn declared(&self) -> bool {
        matches!(
            self.0.layout.held,
            shape::layout::Held::Stated(_) | shape::layout::Held::Wrong(_)
        )
    }

    fn matched(&self, found: &mut Found) {
        for (path, exists) in &self.0.bounds {
            if !exists {
                found.push(wrong(
                    &rule::BOUNDARY_EXISTS,
                    format!("boundary names {path} which does not exist"),
                ));
            }
        }
    }

    fn anchored(&self, found: &mut Found) {
        let held = self.0;
        if !held.rust || held.topology.root == Some(true) {
            return;
        }
        let Some(repo) = &held.repo else {
            return;
        };
        let anchors: Vec<&String> = held
            .named
            .iter()
            .filter(|(_, name)| name == repo)
            .map(|(seat, _)| seat)
            .collect();
        if anchors.is_empty() {
            found.push(wrong(
                &rule::ANCHOR_PRESENT,
                format!("no crate is named {repo}, the anchor is missing"),
            ));
        }
        if anchors.len() > 1 {
            found.push(wrong(
                &rule::ANCHOR_UNIQUE,
                format!(
                    "{} crates are named {repo}, the anchor must be alone",
                    anchors.len()
                ),
            ));
        }
        let api = format!("{repo}-api");
        let mut seats: BTreeSet<&str> = anchors.iter().map(|seat| seat.as_str()).collect();
        for (seat, name) in held
            .named
            .iter()
            .filter(|(_, name)| name == "api" || name == &api)
        {
            if held.entries.contains(seat) {
                seats.insert(seat);
            } else if name == "api" {
                found.push(wrong(
                    &rule::API_ENTRYPOINT,
                    format!("api crate at {seat} is headless"),
                ));
            }
        }
        for seat in &held.derived {
            if !seats.contains(seat.as_str()) {
                found.push(wrong(
                    &rule::CASCADE_DERIVES_IN_ANCHOR,
                    format!("Cascade derives in {seat}, outside the anchor"),
                ));
            }
        }
    }

    fn prefixed(&self, found: &mut Found) {
        let held = self.0;
        let ns = held.ns.as_deref();
        let expected = ns.map(|name| name.to_ascii_uppercase().replace('-', "_"));
        if held.rust
            && let (Some(ns), Some(expected)) = (ns, expected.as_deref())
        {
            self.attributes(ns, expected, found);
        }
        if ns != Some("api") {
            let target = expected.as_deref().unwrap_or("<NS>");
            for (path, key) in &held.chart.env {
                found.push(wrong(
                    &rule::CONFIG_PREFIX_IDENTITY,
                    format!(
                        "{path} declares container env {key} instead of {target}_*; see: plumb cookbook structure.config-prefix-identity"
                    ),
                ));
            }
        }
    }

    fn attributes(&self, ns: &str, expected: &str, found: &mut Found) {
        let nested = format!("{expected}_");
        for item in &self.0.prefixes {
            let package = self
                .0
                .named
                .iter()
                .find(|(seat, _)| seat == &item.seat)
                .map(|(_, name)| name.as_str())
                .unwrap_or("");
            match item.value.as_deref() {
                None if package != ns => found.push(wrong(
                    &rule::CONFIG_PREFIX_IDENTITY,
                    format!(
                        "bare #[plumb::config::prefix] in {} (crate {package}) sits outside anchor {ns}; use #[plumb::config::prefix(\"{expected}\")]; see: plumb cookbook structure.config-prefix-identity",
                        item.file
                    ),
                )),
                Some(value) if value != expected && !value.starts_with(&nested) => {
                    found.push(wrong(
                        &rule::CONFIG_PREFIX_IDENTITY,
                        format!(
                            "config prefix \"{value}\" in {} does not match identity {expected}; see: plumb cookbook structure.config-prefix-identity",
                            item.file
                        ),
                    ));
                }
                _ => {}
            }
        }
    }
}
