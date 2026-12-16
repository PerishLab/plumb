use super::simplex::Tree;
use super::text;
use crate::shape::release::Simplex;
use crate::shape::workflow::seal::Seal;
use crate::shape::workflow::simplex::lemmas;
use std::path::{Path, PathBuf};
use std::process::Output;

pub(in crate::command) struct Vault {
    root: PathBuf,
    dir: tempfile::TempDir,
    remote: Option<String>,
    missing: Option<String>,
}

#[derive(Default, serde::Deserialize)]
pub(in crate::command) struct Manifest {
    #[serde(default)]
    pub release: Release,
}

#[derive(Default, serde::Deserialize)]
pub(in crate::command) struct Release {
    pub simplex: Option<Simplex>,
    pub specs: Option<plumb::specs::Declaration>,
}

pub(in crate::command) struct Target<'a> {
    pub commit: &'a str,
    pub simplex: Option<&'a Simplex>,
    pub project: Option<&'a str>,
    pub prior: Option<&'a str>,
}

pub(in crate::command) struct Point<'a> {
    pub marker: &'a str,
    pub reference: Option<&'a str>,
    pub commit: &'a str,
}

pub(in crate::command) struct Boundary<'a> {
    pub prior: Point<'a>,
    pub candidate: Point<'a>,
    pub target: &'a str,
}

impl Vault {
    pub(in crate::command) fn open(root: &Path, remote: Option<&str>) -> Result<Self, String> {
        let origin = Origin(root);
        let objects = origin.objects()?;
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        text(
            "initialize isolated git repository",
            run(dir.path(), &["init", "--bare", "-q"])?,
        )?;
        let alternates = dir.path().join("objects/info/alternates");
        if let Some(parent) = alternates.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let path = objects.to_str().ok_or("git objects path is not UTF-8")?;
        std::fs::write(&alternates, format!("{path}\n")).map_err(|error| error.to_string())?;
        let mut vault = Self {
            root: root.to_path_buf(),
            dir,
            remote: None,
            missing: None,
        };
        if let Some(name) = remote {
            match origin.read(&["remote", "get-url", name]) {
                Ok(url) => {
                    let resolved = origin.resolve(&url);
                    text(
                        "configure isolated remote",
                        run(vault.dir.path(), &["remote", "add", name, &resolved])?,
                    )?;
                    vault.remote = Some(name.to_string());
                }
                Err(error) => vault.missing = Some(error),
            }
        }
        Ok(vault)
    }

    pub(in crate::command) fn listing(&self) -> Result<String, String> {
        let remote = self.remote()?;
        text(
            "list the remote",
            run(self.dir.path(), &["ls-remote", "--heads", "--tags", remote])?,
        )
    }

    pub(in crate::command) fn commit(&self, rev: &str) -> Result<String, String> {
        Origin(&self.root).read(&["rev-parse", "--verify", &format!("{rev}^{{commit}}")])
    }

    pub(in crate::command) fn ensure(
        &self,
        reference: Option<&str>,
        commit: &str,
    ) -> Result<(), String> {
        if self.present(commit)? {
            return Ok(());
        }
        let remote = self.remote()?;
        let reference = reference
            .ok_or_else(|| format!("missing commit {commit} and no remote ref to fetch"))?;
        text(
            "fetch isolated git source",
            run(self.dir.path(), &["fetch", "--no-tags", remote, reference])?,
        )?;
        if !self.present(commit)? {
            return Err(format!("fetched {reference} does not contain {commit}"));
        }
        Ok(())
    }

    pub(in crate::command) fn manifest(&self, commit: &str) -> Result<Option<Manifest>, String> {
        let entry = text(
            "locate plumb.toml",
            run(
                self.dir.path(),
                &["ls-tree", "--full-tree", commit, "--", "plumb.toml"],
            )?,
        )?;
        if entry.is_empty() {
            return Ok(None);
        }
        if !entry.starts_with("100644 blob ") && !entry.starts_with("100755 blob ") {
            return Err(format!("{commit}:plumb.toml must be a regular file"));
        }
        let path = format!("{commit}:plumb.toml");
        let body = text("read plumb.toml", run(self.dir.path(), &["show", &path])?)?;
        let manifest: Manifest =
            toml::from_str(&body).map_err(|error| format!("cannot parse {path}: {error}"))?;
        Ok(Some(manifest))
    }

    pub(in crate::command) fn seals(&self, target: &Target<'_>) -> Result<Vec<Seal>, String> {
        let Some(declaration) = target.simplex else {
            return Ok(Vec::new());
        };
        let Some(seats) = published(Some(declaration)) else {
            return Ok(Vec::new());
        };
        let archive = self.extract(target.commit)?;
        declaration.lemmas(archive.path())?;
        if let Some(version) = target.project {
            project(archive.path(), version, target.prior)?;
        }
        let paths = seats
            .iter()
            .map(|seat| format!("lemmas/{seat}"))
            .collect::<Vec<_>>();
        Tree(archive.path()).seals(&paths)
    }

    pub(in crate::command) fn verify(&self, boundary: &Boundary<'_>) -> Result<(), String> {
        self.ensure(boundary.prior.reference, boundary.prior.commit)?;
        self.ensure(boundary.candidate.reference, boundary.candidate.commit)?;
        let before = self.manifest(boundary.prior.commit)?;
        let after = self.manifest(boundary.candidate.commit)?;
        let old = before.as_ref().and_then(|doc| doc.release.simplex.as_ref());
        let now = after.as_ref().and_then(|doc| doc.release.simplex.as_ref());
        if published(old).is_none() && published(now).is_none() {
            return Ok(());
        }
        let previous = self.seals(&Target {
            commit: boundary.prior.commit,
            simplex: old,
            project: Some(boundary.prior.marker),
            prior: None,
        })?;
        let current = self.seals(&Target {
            commit: boundary.candidate.commit,
            simplex: now,
            project: Some(boundary.target),
            prior: Some(boundary.prior.marker),
        })?;
        Seal::evolution(boundary.prior.marker, boundary.target, &previous, &current)
    }

    fn present(&self, commit: &str) -> Result<bool, String> {
        let output = run(
            self.dir.path(),
            &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        )?;
        Ok(output.status.success())
    }

    fn remote(&self) -> Result<&str, String> {
        if let Some(name) = self.remote.as_deref() {
            return Ok(name);
        }
        Err(self
            .missing
            .clone()
            .unwrap_or_else(|| "no git remote configured".into()))
    }

    fn extract(&self, commit: &str) -> Result<tempfile::TempDir, String> {
        let archived = run(self.dir.path(), &["archive", "--format=tar", commit])?;
        if !archived.status.success() {
            return Err(format!(
                "cannot archive {commit}: {}",
                String::from_utf8_lossy(&archived.stderr).trim()
            ));
        }
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        tar::Archive::new(archived.stdout.as_slice())
            .unpack(dir.path())
            .map_err(|error| format!("cannot unpack archived {commit}: {error}"))?;
        Ok(dir)
    }
}

pub(in crate::command) fn published(simplex: Option<&Simplex>) -> Option<&[String]> {
    let simplex = simplex?;
    if simplex.bootstrap {
        return None;
    }
    simplex.lemmas.as_deref().filter(|seats| !seats.is_empty())
}

fn project(root: &Path, version: &str, prior: Option<&str>) -> Result<(), String> {
    let base = bare(version)?;
    let previous = prior.map(bare).transpose()?;
    for seat in lemmas(root)? {
        let path = root.join(&seat).join("simplex.toml");
        let raw = std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {seat}/simplex.toml: {error}"))?;
        let mut doc = raw
            .parse::<toml_edit::DocumentMut>()
            .map_err(|error| format!("{seat}/simplex.toml does not parse: {error}"))?;
        let Some(current) = doc
            .get("lemma")
            .and_then(toml_edit::Item::as_table)
            .and_then(|table| table.get("version"))
            .and_then(toml_edit::Item::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        if current == "0.0.0" || previous.as_deref() == Some(current.as_str()) {
            doc["lemma"]["version"] = toml_edit::value(base.as_str());
            std::fs::write(&path, doc.to_string())
                .map_err(|error| format!("cannot project {seat}/simplex.toml: {error}"))?;
        }
    }
    Ok(())
}

fn bare(marker: &str) -> Result<String, String> {
    let trimmed = marker.strip_prefix('v').unwrap_or(marker);
    let core = trimmed.split('-').next().unwrap_or(trimmed);
    let parsed =
        semver::Version::parse(core).map_err(|_| format!("invalid release version: {marker}"))?;
    Ok(format!(
        "{}.{}.{}",
        parsed.major, parsed.minor, parsed.patch
    ))
}

struct Origin<'a>(&'a Path);

impl Origin<'_> {
    fn objects(&self) -> Result<PathBuf, String> {
        let common = self.read(&["rev-parse", "--git-common-dir"])?;
        let path = PathBuf::from(&common);
        let full = if path.is_absolute() {
            path
        } else {
            self.0.join(path)
        };
        let objects = full.join("objects");
        std::fs::canonicalize(&objects)
            .map_err(|error| format!("cannot resolve git objects {}: {error}", objects.display()))
    }

    fn resolve(&self, url: &str) -> String {
        if url.contains("://") || scp(url) || Path::new(url).is_absolute() {
            return url.to_string();
        }
        let joined = self.0.join(url);
        std::fs::canonicalize(&joined)
            .unwrap_or(joined)
            .to_string_lossy()
            .into_owned()
    }

    fn read(&self, args: &[&str]) -> Result<String, String> {
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push("--no-optional-locks");
        full.extend_from_slice(args);
        text("read git state", run(self.0, &full)?)
    }
}

fn scp(url: &str) -> bool {
    let Some((host, _)) = url.split_once(':') else {
        return false;
    };
    !host.is_empty() && !host.contains('/')
}

fn run(cwd: &Path, args: &[&str]) -> Result<Output, String> {
    let started = std::time::Instant::now();
    let result = plumb::config::detached("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("cannot run \"git\": {error}"));
    let ok = result.as_ref().is_ok_and(|out| out.status.success());
    plumb::observation::git(args, started, ok);
    result
}
