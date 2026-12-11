use super::{identity, rejoin};
use crate::shape::release::Spec;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
pub struct Release {
    pub product: String,
    pub attachments: BTreeSet<String>,
    pub executables: Vec<String>,
    pub placements: Vec<String>,
    pub libraries: Vec<String>,
    pub widths: BTreeMap<String, usize>,
    pub refusal: Option<String>,
    pub misnamed: Option<String>,
    pub blind: Option<String>,
    pub unsettled: Option<String>,
}

pub struct Root<'a>(pub &'a Path);

impl Root<'_> {
    pub fn release(&self) -> Release {
        let manifest = self.0.join("plumb.toml");
        if !manifest.is_file() || !seated(&manifest) {
            return Release::default();
        }
        match Spec::read(&manifest) {
            Ok(spec) => self.held(&spec),
            Err(refusal) => Release {
                refusal: Some(refusal),
                ..Release::default()
            },
        }
    }

    pub fn sites(&self) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let Ok(entries) = std::fs::read_dir(self.0.join("apps")) else {
            return found;
        };
        for entry in entries.flatten() {
            if entry.path().join("wrangler.jsonc").exists() {
                found.insert(entry.file_name().to_string_lossy().to_string());
            }
        }
        found
    }

    fn held(&self, spec: &Spec) -> Release {
        let attachments = attachments(spec);
        Release {
            product: spec.product.clone(),
            attachments,
            executables: spec.lines(),
            placements: spec.placements(),
            libraries: spec
                .cargo
                .as_ref()
                .map_or_else(Vec::new, |cargo| cargo.platforms()),
            widths: widths(spec),
            refusal: None,
            misnamed: misnamed(self.0, &spec.product),
            blind: identity::Seat(self.0).blind(&spec.product, plumb::commit!("PLUMB")),
            unsettled: rejoin::unsettled(self.0),
        }
    }
}

fn seated(manifest: &Path) -> bool {
    std::fs::read_to_string(manifest)
        .ok()
        .map(|text| match text.parse::<toml::Table>() {
            Ok(table) => {
                table.contains_key("release") || plumb::specs::Manifest::admit(&text).is_err()
            }
            Err(_) => true,
        })
        .unwrap_or(false)
}

fn misnamed(root: &Path, ns: &str) -> Option<String> {
    if !root.join(".git").exists() {
        return None;
    }
    let output = plumb::config::detached("git")
        .arg("-C")
        .arg(root)
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let origin = String::from_utf8_lossy(&output.stdout);
    let repository = origin
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', ':'])
        .next()?;
    (!ns.is_empty() && ns != repository).then(|| {
        format!("[identity] ns {ns} differs from the repository name {repository}; Wharf names the product after the repository")
    })
}

fn attachments(spec: &Spec) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = spec.surface().into_iter().map(str::to_string).collect();
    if spec.skill {
        found.insert("skill".to_string());
    }
    found
}

fn widths(spec: &Spec) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    if let Some(cargo) = &spec.cargo {
        found.insert("cargo".to_string(), cargo.packages.len());
    }
    if let Some(npm) = &spec.npm {
        found.insert("npm".to_string(), npm.packages.len());
    }
    found
}

#[cfg(test)]
#[path = "lemma.rs"]
mod lemma;

#[cfg(test)]
mod tests {
    use super::Root;
    use crate::shape::release::{Seed, Spec};
    use std::path::Path;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const HEAD: &str = "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = [\"simplex\"]\ntargets = [\"x86_64-unknown-linux-gnu\", \"aarch64-apple-darwin\", \"x86_64-pc-windows-msvc\"]\n";
    const SEED: &str = "[release.simplex.seed.x86_64-unknown-linux-gnu]\nurl = \"https://releases.simplex.perish.uk/seed\"\ndigest = \"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"\n[release.simplex.seed.aarch64-apple-darwin]\nurl = \"https://releases.simplex.perish.uk/seed\"\ndigest = \"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"\n[release.simplex.seed.x86_64-pc-windows-msvc]\nurl = \"https://releases.simplex.perish.uk/seed\"\ndigest = \"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"\n";

    fn decode(root: &Path, text: &str) -> Result<Spec, String> {
        Spec::decode(root, text, "fixture")
    }

    fn plant(root: &Path, lemmas: bool) {
        let _ = std::fs::remove_file(root.join("simplex.toml"));
        let _ = std::fs::remove_file(root.join("apps/simplex/main.sx"));
        std::fs::write(root.join("simplex.toml"), "").unwrap();
        std::fs::create_dir_all(root.join("apps/simplex")).unwrap();
        std::fs::write(root.join("apps/simplex/main.sx"), "").unwrap();
        if lemmas {
            let path = root.join("lemmas/cli");
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("process.sx"), "").unwrap();
        } else {
            let _ = std::fs::remove_dir_all(root.join("lemmas"));
        }
    }

    fn refused(root: &Path, text: &str, reason: &str) {
        let error = decode(root, text).expect_err(text);
        assert!(error.contains(reason), "{error}");
    }

    #[test]
    fn accepted() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        plant(root, true);
        std::fs::write(
            root.join("plumb.toml"),
            format!("{HEAD}[release.simplex]\nbootstrap = true\n{SEED}"),
        )
        .unwrap();
        let spec = decode(
            root,
            &format!("{HEAD}[release.simplex]\nbootstrap = true\n{SEED}"),
        )
        .expect("bootstrap");
        assert!(spec.simplex.as_ref().expect("simplex").bootstrap);
        let seed: Vec<&Seed> = spec
            .simplex
            .as_ref()
            .expect("simplex")
            .seed
            .values()
            .collect();
        assert_eq!(seed.len(), 3);
        assert_eq!(spec.surface(), vec!["binary", "simplex"]);
        let held = Root(root).release();
        assert!(held.refusal.is_none(), "{:?}", held.refusal);
        assert!(held.attachments.contains("binary"));
        assert!(held.attachments.contains("simplex"));
        assert!(!held.attachments.contains("skill"));
        assert!(held.widths.is_empty());
        std::fs::remove_dir_all(root.join("lemmas")).unwrap();
        decode(
            root,
            &format!("{HEAD}[release.simplex]\nbootstrap = false\n"),
        )
        .expect("plain");
        decode(root, &format!("{HEAD}[release.simplex]\n{SEED}")).expect("seeded");
    }

    #[test]
    fn refusals() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        plant(root, true);
        std::fs::remove_file(root.join("simplex.toml")).unwrap();
        refused(
            root,
            &format!("{HEAD}[release.simplex]\n"),
            "requires a regular simplex.toml",
        );
        plant(root, false);
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        refused(
            root,
            &format!("{HEAD}[release.simplex]\n"),
            "forbids Cargo.toml and [release.cargo]",
        );
        std::fs::remove_file(root.join("Cargo.toml")).unwrap();
        refused(
            root,
            &format!(
                "{HEAD}[release.simplex]\n[release.cargo]\nregistry = \"perish\"\npackages = [\"simplex\"]\n"
            ),
            "forbids Cargo.toml and [release.cargo]",
        );
        std::fs::remove_file(root.join("apps/simplex/main.sx")).unwrap();
        refused(
            root,
            &format!("{HEAD}[release.simplex]\n"),
            "binary simplex requires apps/simplex/main.sx",
        );
        plant(root, false);
        #[cfg(unix)]
        {
            std::fs::remove_file(root.join("simplex.toml")).unwrap();
            std::fs::write(root.join("held.toml"), "").unwrap();
            std::os::unix::fs::symlink("held.toml", root.join("simplex.toml")).unwrap();
            refused(
                root,
                &format!("{HEAD}[release.simplex]\n"),
                "requires a regular simplex.toml",
            );
            plant(root, false);
            std::fs::remove_file(root.join("apps/simplex/main.sx")).unwrap();
            std::fs::write(root.join("apps/simplex/held.sx"), "").unwrap();
            std::os::unix::fs::symlink("held.sx", root.join("apps/simplex/main.sx")).unwrap();
            refused(
                root,
                &format!("{HEAD}[release.simplex]\n"),
                "binary simplex requires apps/simplex/main.sx",
            );
            plant(root, false);
        }
        refused(
            root,
            "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = [\"simplex\"]\ntargets = [\"aarch64-unknown-linux-musl\"]\n[release.simplex]\n",
            "unsupported target aarch64-unknown-linux-musl",
        );
        refused(
            root,
            &format!("{HEAD}[release.simplex]\nbootstrap = true\n"),
            "bootstrap requires lemmas/cli/process.sx",
        );
        std::fs::create_dir_all(root.join("apps/other")).unwrap();
        std::fs::write(root.join("apps/other/main.sx"), "").unwrap();
        refused(
            root,
            "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = [\"other\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\nbootstrap = true\n",
            "bootstrap requires binary simplex",
        );
        refused(
            root,
            "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = []\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\n",
            "requires at least one declared binary or lemma",
        );
        refused(
            root,
            &format!(
                "{HEAD}[release.simplex]\n[release.simplex.seed.x86_64-unknown-linux-gnu]\nurl = \"https://example.invalid/seed\"\ndigest = \"{DIGEST}\"\n"
            ),
            "must cover the exact declared release targets",
        );
        refused(
            root,
            &format!(
                "{HEAD}[release.simplex]\n{}",
                SEED.replace("https://", "http://")
            ),
            "url must be one https URL",
        );
        refused(
            root,
            &format!("{HEAD}[release.simplex]\n{SEED}").replace(DIGEST, "abc"),
            "digest must be 64 lowercase hex characters",
        );
    }
}
