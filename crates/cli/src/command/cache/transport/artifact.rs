use super::inputs::digest;
use super::request::Client;
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
pub(super) struct Listing {
    pub artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
pub(super) struct Artifact {
    pub id: u64,
    pub name: String,
    #[serde(rename = "size_in_bytes")]
    pub size: u64,
    pub digest: Option<String>,
    pub expired: bool,
    #[serde(rename = "workflow_run")]
    pub run: Option<Reference>,
}

#[derive(Deserialize)]
pub(super) struct Reference {
    pub id: u64,
    #[serde(default, rename = "run_attempt")]
    pub attempt: Option<u64>,
}

pub(super) struct Slot {
    pub attempt: u64,
    pub exact: bool,
}

impl Artifact {
    pub fn slot(&self, family: &str, exact: &str) -> Option<Slot> {
        if self.expired || self.size == 0 || self.size > 10 * 1024 * 1024 * 1024 {
            return None;
        }
        self.digest
            .as_ref()?
            .strip_prefix("sha256:")
            .filter(|sha| super::carrier::hex(sha))?;
        let (producer, attempt) = self.name.strip_prefix(family)?.split_once('-')?;
        if !super::carrier::hex(producer) {
            return None;
        }
        Some(Slot {
            attempt: attempt
                .parse::<u64>()
                .ok()
                .filter(|attempt| *attempt != 0)?,
            exact: self.name.starts_with(exact),
        })
    }

    pub fn download(&self, client: &Client, repository: &str, target: &Path) -> Result<(), String> {
        crate::diagnostic::event(
            "material.candidate",
            || serde_json::json!({"artifact":self.id,"bytes":self.size,"run":self.run.as_ref().map(|run|run.id)}),
        );
        let parent = target.parent().ok_or("cache artifact has no parent")?;
        std::fs::create_dir_all(parent).map_err(|_| "cannot stage cache artifact")?;
        let archive =
            tempfile::NamedTempFile::new_in(parent).map_err(|_| "cannot stage cache artifact")?;
        crate::diagnostic::measure("material.download", || {
            client.download(
                &format!("repos/{repository}/actions/artifacts/{}/zip", self.id),
                archive.path(),
                self.size,
            )
        })?;
        let sha = format!(
            "sha256:{}",
            crate::diagnostic::measure("material.digest", || digest(archive.path()))?
        );
        if self.digest.as_deref() != Some(&sha) {
            return Err("GitHub cache artifact digest mismatch".into());
        }
        let mut zip =
            zip::ZipArchive::new(archive.reopen().map_err(|_| "cannot read cache artifact")?)
                .map_err(|_| "cache artifact is not a ZIP")?;
        if zip.len() != 1 {
            return Err("cache artifact contains undeclared files".into());
        }
        let mut entry = zip
            .by_index(0)
            .map_err(|_| "cannot read cache artifact entry")?;
        if Path::new(entry.name()) != target.file_name().ok_or("cache parcel has no name")? {
            return Err("cache artifact parcel name mismatch".into());
        }
        if entry.size() > 10 * 1024 * 1024 * 1024 {
            return Err("cache artifact parcel exceeds its bound".into());
        }
        if let Ok(metadata) = std::fs::symlink_metadata(target)
            && (!metadata.is_file() || metadata.file_type().is_symlink())
        {
            return Err("cache artifact refuses a foreign parcel".into());
        }
        let mut file =
            tempfile::NamedTempFile::new_in(parent).map_err(|_| "cannot stage cache parcel")?;
        std::io::copy(&mut entry, &mut file).map_err(|_| "cannot extract cache parcel")?;
        file.persist(target)
            .map_err(|_| "cannot publish cache parcel")?;
        Ok(())
    }
}

pub(super) fn location(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    if url.len() > 8192 {
        return false;
    }
    !host.is_empty() && !host.contains('@') && !host.contains('\\')
}

#[cfg(test)]
mod tests {
    use super::Artifact;

    fn artifact(name: String) -> Artifact {
        Artifact {
            id: 1,
            name,
            size: 1024,
            digest: Some(format!("sha256:{}", "a".repeat(64))),
            expired: false,
            run: None,
        }
    }

    fn name(world: char, producer: char, attempt: &str) -> String {
        format!(
            "guard-material-v1-{}-{}-{attempt}",
            world.to_string().repeat(64),
            producer.to_string().repeat(64)
        )
    }

    #[test]
    fn redirect() {
        assert!(super::location(
            "https://storage.example/artifact?signature=value"
        ));
        for url in [
            "http://storage.example/a",
            "https:///missing",
            "https://token@storage.example/a",
            "https://storage.example\\@foreign/a",
        ] {
            assert!(!super::location(url), "{url}");
        }
    }

    #[test]
    fn selection() {
        let family = format!("guard-material-v1-{}-", "a".repeat(64));
        let exact = format!("{family}{}-", "c".repeat(64));
        let mut held = artifact(name('a', 'c', "2"));
        let slot = held.slot(&family, &exact).unwrap();
        assert_eq!((slot.attempt, slot.exact), (2, true));
        held.name = name('a', 'd', "3");
        let slot = held.slot(&family, &exact).unwrap();
        assert_eq!((slot.attempt, slot.exact), (3, false));
        held.name = name('b', 'c', "2");
        assert!(held.slot(&family, &exact).is_none());
        held.name = name('a', 'c', "0");
        assert!(held.slot(&family, &exact).is_none());
        held.name = format!("{family}short-2");
        assert!(held.slot(&family, &exact).is_none());
        held.name = name('a', 'c', "2");
        held.expired = true;
        assert!(held.slot(&family, &exact).is_none());
        held.expired = false;
        held.digest = Some("sha256:unverified".into());
        assert!(held.slot(&family, &exact).is_none());
    }

    #[test]
    fn order() {
        let family = format!("guard-material-v1-{}-", "a".repeat(64));
        let exact = format!("{family}{}-", "c".repeat(64));
        let listed = [
            name('a', 'd', "9"),
            name('a', 'c', "1"),
            name('a', 'e', "5"),
        ];
        let mut found = listed
            .iter()
            .map(|name| artifact(name.clone()))
            .filter_map(|held| held.slot(&family, &exact).map(|slot| (held, slot)))
            .collect::<Vec<_>>();
        found.sort_by_key(|(_, slot)| !slot.exact);
        let names = found
            .iter()
            .map(|(held, _)| held.name.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [listed[1].clone(), listed[0].clone(), listed[2].clone()]
        );
    }

    use super::super::provider::Run;

    #[test]
    fn admission() {
        let mut run = Run {
            path: ".github/workflows/guard.yml".into(),
            event: "pull_request".into(),
            status: "completed".into(),
            conclusion: Some("success".into()),
            head: "a".repeat(40),
            attempt: 2,
            requests: Vec::new(),
        };
        assert!(run.admitted(2));
        assert!(!run.admitted(1));
        run.conclusion = Some("failure".into());
        assert!(!run.admitted(2));
        run.conclusion = Some("success".into());
        run.path = ".github/workflows/foreign.yml".into();
        assert!(!run.admitted(2));
        run.path = ".github/workflows/guard.yml".into();
        run.event = "workflow_dispatch".into();
        assert!(!run.admitted(2));
    }

    #[test]
    fn request() {
        assert_eq!(
            super::super::provider::numbered("refs/pull/294/merge"),
            Some(294)
        );
        assert_eq!(
            super::super::provider::numbered("refs/pull/294/head"),
            Some(294)
        );
        assert_eq!(super::super::provider::numbered("refs/pull/0/merge"), None);
        assert_eq!(
            super::super::provider::numbered("refs/heads/auto/294"),
            None
        );
        assert_eq!(
            super::super::provider::numbered("refs/pull/294/other"),
            None
        );
        assert_eq!(super::super::provider::numbered("refs/pull/merge"), None);
    }

    #[test]
    fn window() {
        let tree = "b".repeat(40);
        let mut trees = std::collections::BTreeSet::new();
        trees.insert(tree.clone());
        assert!(super::super::provider::belongs(&trees, &tree, None, &[]));
        assert!(!super::super::provider::belongs(
            &trees,
            &"c".repeat(40),
            None,
            &[294]
        ));
        assert!(super::super::provider::belongs(
            &trees,
            &"c".repeat(40),
            Some(294),
            &[294]
        ));
        assert!(!super::super::provider::belongs(
            &trees,
            &"c".repeat(40),
            Some(294),
            &[295]
        ));
        assert!(!super::super::provider::belongs(
            &trees,
            &"c".repeat(40),
            Some(294),
            &[]
        ));
        assert!(!super::super::provider::belongs(
            &trees,
            &"c".repeat(40),
            None,
            &[294]
        ));
    }
}
