use super::course::Course;
use super::owed::{Seat, observed, successor::Stage};
use super::value;
use super::wharf::{git, reference, repository, text};
use crate::shape::release::Spec;
use plumb::land::rejoin::tags;
use std::path::PathBuf;

struct Line {
    root: PathBuf,
    remote: String,
    listing: String,
    spec: Spec,
}

impl Line {
    fn read(remote: &str) -> Result<Self, String> {
        let root = super::worktree::root()?;
        repository(&text(
            "read the remote",
            git(&root, &["remote", "get-url", remote])?,
        )?)?;
        let listing = text(
            "list the remote",
            git(&root, &["ls-remote", "--heads", "--tags", remote])?,
        )?;
        let spec = Spec::controller(&root)?;
        Ok(Self {
            root,
            remote: remote.to_string(),
            listing,
            spec,
        })
    }

    fn seat(&self) -> Seat<'_> {
        Seat {
            root: &self.root,
            remote: &self.remote,
            listing: &self.listing,
            spec: &self.spec,
        }
    }

    fn marked(&self, name: &str) -> Option<String> {
        tags(&self.listing)
            .into_iter()
            .find_map(|(held, commit)| (held == name).then(|| commit.to_string()))
    }

    fn released(&self, version: &str) -> Result<Option<String>, String> {
        if let Some(commit) = self.marked(version) {
            return Ok(Some(commit));
        }
        let authority = super::super::release::authority(&self.root)?;
        let url = plumb::seat::release::Authority::new(&authority)?.seal("stable", version);
        let Some(body) = plumb::bucket::fetch(&url)? else {
            return Ok(None);
        };
        let seal: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|error| format!("{url} does not parse: {error}"))?;
        if seal["releaseVersion"] != version {
            return Err(format!("{url} names another version"));
        }
        seal["commit"]
            .as_str()
            .map(|commit| Some(commit.to_string()))
            .ok_or_else(|| format!("{url} names no commit"))
    }

    fn home(&self, commit: &str) -> Result<bool, String> {
        let main = reference(&self.listing, "refs/heads/main")
            .ok_or_else(|| format!("{} has no main", self.remote))?;
        Ok(crate::shape::pair::rejoin::settled(
            &self.root, commit, &main,
        ))
    }

    fn fetch(&self, remote: &str, reference: &str) -> Result<(), String> {
        text(
            "fetch the line's origin",
            git(&self.root, &["fetch", "--no-tags", remote, reference])?,
        )
        .map(|_| ())
    }
}

pub(in crate::command) fn open(
    raw: &str,
    remote: &str,
    dry: bool,
    successor: Option<&str>,
) -> Result<String, String> {
    let version = value::version(&named(raw), "stable")?;
    let branch = value::branch(&version);
    let line = Line::read(remote)?;
    if reference(&line.listing, &format!("refs/heads/{branch}")).is_some() {
        return Err(format!("{branch} is already open on {remote}"));
    }
    if line.marked(&version).is_some() {
        return Err(format!(
            "{version} already stands as stable; a released line never reopens"
        ));
    }
    value::ascends(&line.listing, remote, &version)?;
    line.seat().ordinary(&version, successor)?;
    let source = "refs/heads/main";
    let head = reference(&line.listing, source)
        .ok_or_else(|| format!("{remote} has no main to open a line from"))?;
    boundary(&line, &version, source, &head)?;
    let route = match successor {
        Some(blob) => line.seat().successor(blob, &version, Stage::Open(&head))?,
        None => remote.to_string(),
    };
    let remote = route.as_str();
    let mut course = Course::new(dry);
    course.step(format!("git fetch {remote} {source}"), || {
        line.fetch(remote, source)
    })?;
    course.step(
        format!("git push {remote} {head}:refs/heads/{branch}"),
        || {
            text(
                "open the release line",
                git(
                    &line.root,
                    &["push", remote, &format!("{head}:refs/heads/{branch}")],
                )?,
            )
        },
    )?;
    if course.dry() {
        return Ok(course.plan());
    }
    Ok(format!("opened {branch} at {head} from main"))
}

pub(in crate::command) fn close(
    raw: &str,
    abandon: bool,
    remote: &str,
    dry: bool,
) -> Result<String, String> {
    let version = value::version(&named(raw), "stable")?;
    let branch = value::branch(&version);
    let line = Line::read(remote)?;
    let head = reference(&line.listing, &format!("refs/heads/{branch}"))
        .ok_or_else(|| format!("{remote} has no {branch}; nothing to close"))?;
    line.fetch(remote, &format!("refs/heads/{branch}"))?;
    line.fetch(remote, "refs/heads/main")?;
    match (line.released(&version)?, abandon) {
        (Some(commit), false) => released(&line, &version, &commit, &head)?,
        (Some(_), true) => {
            return Err(format!(
                "{version} stands as stable; close its line without --abandon"
            ));
        }
        (None, false) => {
            return Err(format!(
                "{version} has no stable marker; close an unreleased line with --abandon"
            ));
        }
        (None, true) => unreleased(&line, &version, &head, &branch)?,
    }
    let mut course = Course::new(dry);
    let lease = format!("--force-with-lease=refs/heads/{branch}:{head}");
    course.step(
        format!("git push {lease} {remote} :refs/heads/{branch}"),
        || {
            text(
                "close the release line",
                git(
                    &line.root,
                    &["push", &lease, remote, &format!(":refs/heads/{branch}")],
                )?,
            )
        },
    )?;
    if course.dry() {
        return Ok(course.plan());
    }
    let closed = format!("closed {branch} at {head}; its markers keep its history");
    if abandon {
        return Ok(closed);
    }
    let home = plumb::config::home();
    let mut lines = vec![closed];
    if let Some(note) = super::owed::settle::remaining(&line.seat(), &version) {
        lines.push(note);
    }
    if let Some(seen) = observed(&line.spec, &version, home.as_deref()) {
        lines.push(seen);
    }
    Ok(lines.join("\n"))
}

pub(in crate::command) fn owed(version: Option<&str>, remote: &str) -> Result<String, String> {
    let line = Line::read(remote)?;
    let marker = version.map(named);
    let home = plumb::config::home();
    line.seat().report(marker.as_deref(), home.as_deref())
}

fn released(line: &Line, version: &str, commit: &str, head: &str) -> Result<(), String> {
    if head != commit && !line.home(head)? {
        return Err(format!(
            "release/{version} stands at {head}, past stable {version} at {commit}, and main does not hold it; land those commits into main or open another line before closing"
        ));
    }
    if !line.home(commit)? {
        return Err(format!(
            "stable {version} is not yet in main; run plumb release rejoin before closing its line"
        ));
    }
    Ok(())
}

fn unreleased(line: &Line, version: &str, head: &str, branch: &str) -> Result<(), String> {
    let prefix = format!("{version}-");
    let recorded = tags(&line.listing)
        .into_iter()
        .any(|(name, commit)| name.starts_with(&prefix) && commit == head);
    if recorded || line.home(head)? {
        return Ok(());
    }
    Err(format!(
        "{branch} stands at {head}, which neither main nor any marker of {version} holds; abandoning it would lose those commits"
    ))
}

fn boundary(line: &Line, version: &str, source: &str, head: &str) -> Result<(), String> {
    let Some(prior) = super::owed::below(&line.listing, version) else {
        return Ok(());
    };
    let vault = super::vault::Vault::open(&line.root, Some(&line.remote))?;
    let tag = format!("refs/tags/{}", prior.marker);
    vault.verify(&super::vault::Boundary {
        prior: super::vault::Point {
            marker: &prior.marker,
            reference: Some(&tag),
            commit: &prior.commit,
        },
        candidate: super::vault::Point {
            marker: version,
            reference: Some(source),
            commit: head,
        },
        target: version,
    })
}

fn named(raw: &str) -> String {
    if raw.starts_with('v') {
        raw.to_string()
    } else {
        format!("v{raw}")
    }
}

#[cfg(test)]
mod proof;
