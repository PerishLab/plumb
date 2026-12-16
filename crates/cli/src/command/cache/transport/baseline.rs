use super::super::baseline::{LIMIT, Slot};
use super::artifact::{Artifact, Listing};
use super::inputs::digest;
use super::provider::{self, Commit, Repository, Run};
use super::request::Client;
use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Component, Path};
use std::time::Duration;

pub(crate) use super::super::baseline::{Baseline, SCHEMA, path, read};

const NAME: &str = "guard-runtime";
const ARCHIVE: u64 = 8 * 1024 * 1024;
const ATTEMPTS: usize = 3;

pub(in crate::command::cache) struct Claim<'a> {
    pub repository: &'a str,
    pub run: u64,
    pub attempt: u64,
    pub event: &'a str,
    pub head: &'a str,
    pub tree: &'a str,
    pub merged: Option<&'a Commit>,
}

pub(in crate::command::cache) struct Attempts(usize);

struct Search<'a> {
    client: &'a Client,
    repo: &'a str,
    trees: &'a BTreeSet<String>,
    attempts: Attempts,
}

struct Source<'a>(&'a Path);

pub(crate) fn stage(root: &Path, home: &Path) {
    let file = path(home);
    Source(root).stage(Slot::new(home, &file));
}

pub(crate) fn fetch(root: &Path) -> Result<Option<Baseline>, String> {
    Source(root).fetch()
}

impl Source<'_> {
    fn stage(&self, slot: Slot<'_>) {
        match self.record(slot) {
            Ok(Some(held)) => crate::diagnostic::event("runtime.baseline.staged", || {
                serde_json::json!({
                    "run_id": held.run, "attempt": held.attempt, "commit": held.commit, "tree": held.tree
                })
            }),
            Ok(None) => slot.miss("runtime.baseline.absent", "none"),
            Err(error) => slot.miss("runtime.baseline.miss", &error),
        }
    }

    fn record(&self, slot: Slot<'_>) -> Result<Option<Baseline>, String> {
        let Some(held) = self.fetch()? else {
            return Ok(None);
        };
        slot.write(&held)?;
        Ok(Some(held))
    }

    fn fetch(&self) -> Result<Option<Baseline>, String> {
        let budget = super::super::transfer::budget::budget()?;
        let pages = super::super::transfer::scan::pages()?;
        self.lookup(budget, pages)
    }

    fn lookup(&self, budget: Duration, pages: u64) -> Result<Option<Baseline>, String> {
        let Some(client) = Client::new(self.0, budget)? else {
            return Ok(None);
        };
        let repo = provider::repository(self.0)?;
        let metadata: Repository = client.json(&format!("repos/{repo}"))?;
        let trees = provider::trees(self.0, &metadata.branch)?;
        let mut search = Search {
            client: &client,
            repo: &repo,
            trees: &trees,
            attempts: Attempts::new(),
        };
        for page in 1..=pages {
            let url = format!("repos/{repo}/actions/artifacts?name={NAME}&per_page=20&page={page}");
            let listing: Listing = match client.json(&url) {
                Ok(listing) => listing,
                Err(error) if provider::exhausted(&error) => break,
                Err(error) => return Err(error),
            };
            let count = listing.artifacts.len();
            if let Some(found) = search.scan(listing.artifacts) {
                return Ok(found);
            }
            if count < 20 {
                break;
            }
        }
        Ok(None)
    }
}

impl Attempts {
    pub(in crate::command::cache) fn new() -> Self {
        Self(0)
    }

    pub(in crate::command::cache) fn skip(
        &mut self,
        id: u64,
        error: &str,
    ) -> Option<Option<Baseline>> {
        if provider::exhausted(error) {
            return Some(None);
        }
        crate::diagnostic::event(
            "runtime.baseline.skip",
            || serde_json::json!({"artifact": id, "error": error}),
        );
        self.0 += 1;
        (self.0 >= ATTEMPTS).then_some(None)
    }
}

impl Search<'_> {
    fn scan(&mut self, artifacts: Vec<Artifact>) -> Option<Option<Baseline>> {
        for artifact in artifacts {
            match self.inspect(&artifact) {
                Ok(Some(baseline)) => return Some(Some(baseline)),
                Ok(None) => {}
                Err(error) => {
                    let done = self.attempts.skip(artifact.id, &error);
                    if done.is_some() {
                        return done;
                    }
                }
            }
        }
        None
    }

    fn inspect(&self, artifact: &Artifact) -> Result<Option<Baseline>, String> {
        let Some(expected) = eligible(artifact) else {
            return Ok(None);
        };
        let Some(reference) = artifact.run.as_ref().filter(|run| run.id != 0) else {
            return Ok(None);
        };
        let attempt = self.attempt(reference.id, reference.attempt)?;
        if attempt == 0 {
            return Ok(None);
        }
        let url = format!(
            "repos/{}/actions/runs/{}/attempts/{attempt}",
            self.repo, reference.id
        );
        let run: Run = self.client.json(&url)?;
        if !run.admitted(attempt) {
            return Ok(None);
        }
        let commit: Commit = self
            .client
            .json(&format!("repos/{}/git/commits/{}", self.repo, run.head))?;
        if commit.sha != run.head || !admitted(self.trees, &commit.tree.sha) {
            return Ok(None);
        }
        let archive =
            tempfile::NamedTempFile::new().map_err(|_| "cannot stage runtime baseline")?;
        let zip = format!("repos/{}/actions/artifacts/{}/zip", self.repo, artifact.id);
        self.client.download(&zip, archive.path(), artifact.size)?;
        let raw = extract(archive.path(), expected)?;
        let runtime = plumb::guard::Runtime::parse(&raw)?;
        let merged = self.merged(&run, &commit.tree.sha, &runtime)?;
        Claim {
            repository: self.repo,
            run: reference.id,
            attempt,
            event: &run.event,
            head: &run.head,
            tree: &commit.tree.sha,
            merged: merged.as_ref(),
        }
        .verify(runtime)
        .map(Some)
    }

    fn attempt(&self, id: u64, held: Option<u64>) -> Result<u64, String> {
        if let Some(attempt) = held.filter(|attempt| *attempt != 0) {
            return Ok(attempt);
        }
        let summary: Run = self
            .client
            .json(&format!("repos/{}/actions/runs/{id}", self.repo))?;
        Ok(summary.attempt)
    }

    fn merged(
        &self,
        run: &Run,
        tree: &str,
        runtime: &plumb::guard::Runtime,
    ) -> Result<Option<Commit>, String> {
        if runtime.commit == run.head || run.event != "pull_request" {
            return Ok(None);
        }
        if runtime.guard.tree != tree || runtime.guard.repository != self.repo {
            return Ok(None);
        }
        let url = format!("repos/{}/git/commits/{}", self.repo, runtime.commit);
        self.client.json(&url).map(Some)
    }
}

pub(in crate::command::cache) fn admitted(trees: &BTreeSet<String>, tree: &str) -> bool {
    trees.contains(tree)
}

fn eligible(artifact: &Artifact) -> Option<&str> {
    if artifact.name != NAME || artifact.expired || artifact.size == 0 {
        return None;
    }
    if artifact.size > ARCHIVE {
        return None;
    }
    artifact
        .digest
        .as_deref()
        .filter(|sha| sha.strip_prefix("sha256:").is_some_and(super::carrier::hex))
}

pub(in crate::command::cache) fn extract(
    archive: &Path,
    expected: &str,
) -> Result<Vec<u8>, String> {
    if format!("sha256:{}", digest(archive)?) != expected {
        return Err("runtime baseline artifact digest mismatch".into());
    }
    let file = std::fs::File::open(archive).map_err(|_| "cannot open runtime baseline")?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "runtime baseline is not a ZIP")?;
    if zip.len() != 1 {
        return Err("runtime baseline contains undeclared files".into());
    }
    let entry = zip.by_index(0).map_err(|_| "cannot read baseline entry")?;
    let anchored = Path::new(entry.name())
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !entry.is_file() || entry.size() > LIMIT || !anchored {
        return Err("runtime baseline entry is invalid".into());
    }
    let mut raw = Vec::new();
    entry
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "cannot decode runtime baseline")?;
    if raw.len() as u64 > LIMIT {
        return Err("runtime baseline exceeds 4 MiB".into());
    }
    Ok(raw)
}

impl Claim<'_> {
    pub(in crate::command::cache) fn verify(
        &self,
        runtime: plumb::guard::Runtime,
    ) -> Result<Baseline, String> {
        if self.run == 0 || self.attempt == 0 {
            return Err("runtime baseline run identity is invalid".into());
        }
        if !self.matched(&runtime.commit)
            || runtime.guard.tree != self.tree
            || runtime.guard.repository != self.repository
        {
            return Err("runtime baseline disagrees with workflow run".into());
        }
        Ok(Baseline {
            schema: Some(SCHEMA.into()),
            repository: self.repository.into(),
            run: self.run,
            attempt: self.attempt,
            tree: self.tree.into(),
            commit: runtime.commit,
            guard: runtime.guard,
            digest: runtime.digest,
        })
    }

    fn matched(&self, commit: &str) -> bool {
        if commit == self.head {
            return true;
        }
        self.event == "pull_request"
            && self
                .merged
                .is_some_and(|merged| merged.synthetic(commit, self.tree, self.head))
    }
}

impl Commit {
    fn synthetic(&self, commit: &str, tree: &str, head: &str) -> bool {
        if self.sha != commit || self.tree.sha != tree {
            return false;
        }
        matches!(
            self.parents.as_slice(),
            [base, tip] if base.sha != head && tip.sha == head
        )
    }
}
