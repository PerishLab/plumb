use super::{Mode, finding, rule};
use crate::judge::finding::Seed;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Deserialize)]
pub(super) struct Index {
    enforcement: Mode,
    active: BTreeSet<String>,
    retired: BTreeSet<String>,
}

pub(super) fn namespace(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("plumb.toml")).ok()?;
    let table = text.parse::<toml::Table>().ok()?;
    table
        .get("identity")?
        .get("ns")?
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

impl Index {
    pub(super) fn judge(&self, root: &Path, namespace: Option<&str>) -> Option<Seed> {
        let origin = root
            .join(".git")
            .exists()
            .then(|| plumb::github::remote(root).ok())
            .flatten()
            .filter(|remote| remote.owner.eq_ignore_ascii_case("PerishLab"));
        let repository = origin.as_ref().map(|remote| remote.repo.as_str());
        let name = namespace.or(repository);
        if name.is_some_and(|name| self.retired.contains(name)) {
            return Some(finding(
                Mode::Strict,
                &rule::INDEXED,
                format!("{} is a retired bailiwick", name.unwrap_or_default()),
            ));
        }
        if repository.is_none() && matches!(self.enforcement, Mode::Transitional) {
            return None;
        }
        if !name.is_some_and(|name| self.active.contains(name)) {
            let name = name.unwrap_or("(missing)");
            return Some(finding(
                Mode::Strict,
                &rule::INDEXED,
                format!("{name} is not an active bailiwick"),
            ));
        }
        if namespace.is_none() && repository != Some(".github") {
            return Some(finding(
                self.enforcement,
                &rule::INDEXED,
                "plumb.toml must declare [identity] ns",
            ));
        }
        None
    }
}
