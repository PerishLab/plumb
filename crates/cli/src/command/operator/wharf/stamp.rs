use super::simplex::Tree;
use super::{git, text};
use crate::shape::release::Simplex;
use crate::shape::workflow::seal::Seal;
use std::path::Path;

pub(super) struct Stamp<'a> {
    pub root: &'a Path,
    pub remote: &'a str,
    pub listing: &'a str,
    pub version: &'a str,
    pub head: &'a str,
}

impl Stamp<'_> {
    pub(super) fn verify(&self) -> Result<(), String> {
        let base = self.version.split('-').next().unwrap_or(self.version);
        let branch = format!("refs/heads/{}", super::super::value::branch(base));
        let after = self.seals(&branch, self.head)?;
        let Some(prior) = super::super::owed::below(self.listing, self.version) else {
            return Ok(());
        };
        let reference = format!("refs/tags/{}", prior.marker);
        let before = self.seals(&reference, &prior.commit)?;
        Seal::evolution(&prior.marker, self.version, &before, &after)
    }

    fn seals(&self, reference: &str, commit: &str) -> Result<Vec<Seal>, String> {
        self.fetch(reference, commit)?;
        let Some(declaration) = self.declaration(commit)? else {
            return Ok(Vec::new());
        };
        let Some(seats) = declaration
            .lemmas
            .as_ref()
            .filter(|seats| !seats.is_empty())
        else {
            return Ok(Vec::new());
        };
        let archive = self.extract(commit)?;
        declaration.lemmas(archive.path())?;
        let paths = seats
            .iter()
            .map(|seat| format!("lemmas/{seat}"))
            .collect::<Vec<_>>();
        Tree(archive.path()).seals(&paths)
    }

    fn declaration(&self, commit: &str) -> Result<Option<Simplex>, String> {
        let entry = text(
            "locate plumb.toml",
            git(
                self.root,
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
        let body = text("read plumb.toml", git(self.root, &["show", &path])?)?;
        let manifest: Release =
            toml::from_str(&body).map_err(|error| format!("cannot parse {path}: {error}"))?;
        Ok(manifest.release.simplex)
    }

    fn fetch(&self, reference: &str, commit: &str) -> Result<(), String> {
        let present = git(
            self.root,
            &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        )?;
        if !present.status.success() {
            text(
                "fetch simplex seal source",
                git(self.root, &["fetch", "--no-tags", self.remote, reference])?,
            )?;
        }
        Ok(())
    }

    fn extract(&self, commit: &str) -> Result<tempfile::TempDir, String> {
        let archived = git(self.root, &["archive", "--format=tar", commit])?;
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

#[derive(serde::Deserialize)]
struct Release {
    #[serde(default)]
    release: Declaration,
}

#[derive(Default, serde::Deserialize)]
struct Declaration {
    simplex: Option<Simplex>,
}
