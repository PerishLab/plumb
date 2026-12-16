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

pub(super) struct Claim<'a> {
    pub repository: &'a str,
    pub run: u64,
    pub attempt: u64,
    pub head: &'a str,
    pub tree: &'a str,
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
        for page in 1..=pages {
            let url = format!("repos/{repo}/actions/artifacts?name={NAME}&per_page=20&page={page}");
            let listing: Listing = match client.json(&url) {
                Ok(listing) => listing,
                Err(error) if provider::exhausted(&error) => break,
                Err(error) => return Err(error),
            };
            let count = listing.artifacts.len();
            if let Some(found) = scan(&client, &repo, &trees, listing.artifacts) {
                return Ok(found);
            }
            if count < 20 {
                break;
            }
        }
        Ok(None)
    }
}

fn scan(
    client: &Client,
    repo: &str,
    trees: &BTreeSet<String>,
    artifacts: Vec<Artifact>,
) -> Option<Option<Baseline>> {
    for artifact in artifacts {
        match inspect(client, repo, trees, &artifact) {
            Ok(Some(baseline)) => return Some(Some(baseline)),
            Ok(None) => {}
            Err(error) if provider::exhausted(&error) => return Some(None),
            Err(error) => crate::diagnostic::event(
                "runtime.baseline.skip",
                || serde_json::json!({"artifact": artifact.id, "error": error}),
            ),
        }
    }
    None
}

fn inspect(
    client: &Client,
    repo: &str,
    trees: &BTreeSet<String>,
    artifact: &Artifact,
) -> Result<Option<Baseline>, String> {
    let Some(expected) = eligible(artifact) else {
        return Ok(None);
    };
    let Some(reference) = artifact.run.as_ref().filter(|run| run.id != 0) else {
        return Ok(None);
    };
    let attempt = match reference.attempt.filter(|attempt| *attempt != 0) {
        Some(attempt) => attempt,
        None => {
            let url = format!("repos/{repo}/actions/runs/{}", reference.id);
            let summary: Run = client.json(&url)?;
            if summary.attempt == 0 {
                return Ok(None);
            }
            summary.attempt
        }
    };
    let url = format!(
        "repos/{repo}/actions/runs/{}/attempts/{attempt}",
        reference.id
    );
    let run: Run = client.json(&url)?;
    if !run.admitted(attempt) {
        return Ok(None);
    }
    let commit: Commit = client.json(&format!("repos/{repo}/git/commits/{}", run.head))?;
    if !admitted(trees, &commit.tree.sha) {
        return Ok(None);
    }
    let archive = tempfile::NamedTempFile::new().map_err(|_| "cannot stage runtime baseline")?;
    let zip = format!("repos/{repo}/actions/artifacts/{}/zip", artifact.id);
    client.download(&zip, archive.path(), artifact.size)?;
    let raw = extract(archive.path(), expected)?;
    let claim = Claim {
        repository: repo,
        run: reference.id,
        attempt,
        head: &run.head,
        tree: &commit.tree.sha,
    };
    verify(claim, &raw).map(Some)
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

pub(super) fn verify(claim: Claim<'_>, raw: &[u8]) -> Result<Baseline, String> {
    if claim.run == 0 || claim.attempt == 0 {
        return Err("runtime baseline run identity is invalid".into());
    }
    let runtime = plumb::guard::Runtime::parse(raw)?;
    if runtime.commit != claim.head
        || runtime.guard.tree != claim.tree
        || runtime.guard.repository != claim.repository
    {
        return Err("runtime baseline disagrees with workflow run".into());
    }
    Ok(Baseline {
        schema: Some(SCHEMA.into()),
        repository: claim.repository.into(),
        run: claim.run,
        attempt: claim.attempt,
        tree: claim.tree.into(),
        commit: runtime.commit,
        guard: runtime.guard,
        digest: runtime.digest,
    })
}
