use super::vault::{Boundary, Point, Target, Vault};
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
        let vault = Vault::open(self.root, Some(self.remote))?;
        let Some(prior) = super::super::owed::below(self.listing, self.version) else {
            vault.ensure(Some(&branch), self.head)?;
            let manifest = vault.manifest(self.head)?;
            let simplex = manifest
                .as_ref()
                .and_then(|doc| doc.release.simplex.as_ref());
            vault.seals(&Target {
                commit: self.head,
                simplex,
                project: Some(self.version),
                prior: None,
            })?;
            return Ok(());
        };
        let reference = format!("refs/tags/{}", prior.marker);
        vault.verify(&Boundary {
            prior: Point {
                marker: &prior.marker,
                reference: Some(&reference),
                commit: &prior.commit,
            },
            candidate: Point {
                marker: self.version,
                reference: Some(&branch),
                commit: self.head,
            },
            target: self.version,
        })
    }
}
