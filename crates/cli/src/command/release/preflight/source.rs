use super::{Input, Point, Report};
use crate::command::operator::value;
use crate::command::operator::vault::{self, Manifest, Target, Vault};
use crate::shape::workflow::seal::Seal;
use plumb::land::rejoin::{latest, tags};
use semver::Version;
use std::collections::BTreeSet;

pub(super) struct State {
    pub listing: String,
    pub candidate: String,
    pub previous: Option<(Point, Version)>,
    pub highest: Option<Version>,
    pub lines: Vec<(Version, String, String)>,
    pub manifest: Option<Manifest>,
    pub before: Vec<Seal>,
    pub after: Vec<Seal>,
}

impl State {
    pub(super) fn load(input: &Input<'_>, report: &mut Report) -> Option<Self> {
        let root = match crate::command::operator::root() {
            Ok(root) => root,
            Err(error) => return fail(report, error),
        };
        let vault = match Vault::open(&root, Some(input.remote)) {
            Ok(vault) => vault,
            Err(error) => return fail(report, error),
        };
        let listing = match vault.listing() {
            Ok(listing) => listing,
            Err(error) => return fail(report, error),
        };
        let remote = Remote(&listing);
        let previous = remote.standing();
        report.previous = previous.as_ref().map(|(point, _)| point.clone());
        let highest = remote.highest();
        let open = remote.lines();
        let (candidate, reference) = match remote.resolve(&vault, input.remote, input.candidate) {
            Ok(held) => held,
            Err(error) => return fail(report, error),
        };
        if let Err(error) = vault.ensure(reference.as_deref(), &candidate) {
            return fail(report, error);
        }
        report.candidate = Some(candidate.clone());
        let after = match vault.manifest(&candidate) {
            Ok(manifest) => manifest,
            Err(error) => return fail(report, error),
        };
        let before = match prior(&vault, previous.as_ref()) {
            Ok(manifest) => manifest,
            Err(error) => return fail(report, error),
        };
        let loaded = Loaded {
            vault: &vault,
            previous: previous.as_ref(),
            candidate: &candidate,
            before: before.as_ref(),
            after: after.as_ref(),
        };
        let (old, now) = match loaded.seals(input.target) {
            Ok(pair) => pair,
            Err(error) => return fail(report, error),
        };
        if previous.is_some() {
            match Seal::diff(&old, &now) {
                Ok(changes) => report.changes = changes,
                Err(error) => return fail(report, error),
            }
        }
        Some(Self {
            listing,
            candidate,
            previous,
            highest,
            lines: open,
            manifest: after,
            before: old,
            after: now,
        })
    }
}

struct Loaded<'a> {
    vault: &'a Vault,
    previous: Option<&'a (Point, Version)>,
    candidate: &'a str,
    before: Option<&'a Manifest>,
    after: Option<&'a Manifest>,
}

impl Loaded<'_> {
    fn seals(&self, target: Option<&str>) -> Result<(Vec<Seal>, Vec<Seal>), String> {
        let old = self.before.and_then(|doc| doc.release.simplex.as_ref());
        let now = self.after.and_then(|doc| doc.release.simplex.as_ref());
        if vault::published(old).is_none() && vault::published(now).is_none() {
            return Ok((Vec::new(), Vec::new()));
        }
        let projected = target.and_then(|raw| value::version(raw, "stable").ok());
        let prior = self.previous.map(|(point, _)| point.marker.as_str());
        let left = match self.previous {
            Some((point, _)) => self.vault.seals(&Target {
                commit: &point.commit,
                simplex: old,
                project: Some(&point.marker),
                prior: None,
            })?,
            None => Vec::new(),
        };
        let right = self.vault.seals(&Target {
            commit: self.candidate,
            simplex: now,
            project: projected.as_deref(),
            prior,
        })?;
        Ok((left, right))
    }
}

fn fail<T>(report: &mut Report, error: String) -> Option<T> {
    report.unknowns.push(error);
    None
}

struct Remote<'a>(&'a str);

impl Remote<'_> {
    fn standing(&self) -> Option<(Point, Version)> {
        let held = latest(tags(self.0))?;
        let parsed = Version::parse(held.marker.strip_prefix('v')?).ok()?;
        Some((
            Point {
                marker: held.marker,
                commit: held.commit,
            },
            parsed,
        ))
    }

    fn highest(&self) -> Option<Version> {
        tags(self.0)
            .into_iter()
            .filter_map(|(name, _)| Version::parse(name.strip_prefix('v')?).ok())
            .max()
    }

    fn lines(&self) -> Vec<(Version, String, String)> {
        let released: BTreeSet<Version> = tags(self.0)
            .into_iter()
            .filter_map(|(name, _)| Version::parse(name.strip_prefix('v')?).ok())
            .filter(|version| version.pre.is_empty())
            .collect();
        self.0
            .lines()
            .filter_map(|line| {
                let (commit, reference) = line.split_once('\t')?;
                let branch = reference.strip_prefix("refs/heads/")?;
                let raw = branch.strip_prefix("release/v")?;
                let version = Version::parse(raw).ok()?;
                if !version.pre.is_empty() || released.contains(&version) {
                    return None;
                }
                Some((version, branch.to_string(), commit.to_string()))
            })
            .collect()
    }

    fn resolve(
        &self,
        vault: &Vault,
        remote: &str,
        candidate: Option<&str>,
    ) -> Result<(String, Option<String>), String> {
        let Some(rev) = candidate else {
            if let Some(commit) = self.find("refs/heads/main") {
                return Ok((commit, Some("refs/heads/main".into())));
            }
            return vault
                .commit("HEAD")
                .map(|commit| (commit, None))
                .map_err(|_| format!("{remote} has no main and local HEAD cannot be resolved"));
        };
        if let Some(found) = self.lookup(remote, rev) {
            return Ok(found);
        }
        if let Some(found) = self.advertised(rev) {
            return Ok(found);
        }
        vault
            .commit(rev)
            .map(|commit| (commit, None))
            .map_err(|_| format!("cannot resolve candidate revision {rev}"))
    }

    fn advertised(&self, rev: &str) -> Option<(String, Option<String>)> {
        self.0.lines().find_map(|line| {
            let (object, held) = line.split_once('\t')?;
            if object != rev {
                return None;
            }
            let reference = held.strip_suffix("^{}").unwrap_or(held);
            let peeled = format!("{reference}^{{}}");
            let commit = self.find(&peeled).unwrap_or_else(|| object.to_string());
            Some((commit, Some(reference.to_string())))
        })
    }

    fn lookup(&self, remote: &str, rev: &str) -> Option<(String, Option<String>)> {
        if let Some(branch) = rev.strip_prefix(&format!("{remote}/")) {
            let reference = format!("refs/heads/{branch}");
            if let Some(commit) = self.find(&reference) {
                return Some((commit, Some(reference)));
            }
        }
        if rev.starts_with("refs/") {
            let peeled = format!("{rev}^{{}}");
            if let Some(commit) = self.find(&peeled).or_else(|| self.find(rev)) {
                return Some((commit, Some(rev.to_string())));
            }
        }
        let head = format!("refs/heads/{rev}");
        if let Some(commit) = self.find(&head) {
            return Some((commit, Some(head)));
        }
        let tag = format!("refs/tags/{rev}");
        let peeled = format!("{tag}^{{}}");
        if let Some(commit) = self.find(&peeled).or_else(|| self.find(&tag)) {
            return Some((commit, Some(tag)));
        }
        None
    }

    fn find(&self, name: &str) -> Option<String> {
        self.0.lines().find_map(|line| {
            let (object, held) = line.split_once('\t')?;
            (held == name).then(|| object.to_string())
        })
    }
}

fn prior(vault: &Vault, previous: Option<&(Point, Version)>) -> Result<Option<Manifest>, String> {
    let Some((point, _)) = previous else {
        return Ok(None);
    };
    let tag = format!("refs/tags/{}", point.marker);
    vault.ensure(Some(&tag), &point.commit)?;
    vault.manifest(&point.commit)
}
