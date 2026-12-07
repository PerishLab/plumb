use super::Root;
use crate::shape::release::Spec;
use std::fs;
use std::path::Path;

const HEAD: &str = "[identity]\nns = 'simplex'\n";
const LEMMAS: &str = "[release.simplex]\nlemmas = ['core', 'text.scan2']\n";
const APPS: &str = "[release]\nauthority = 'https://releases.simplex.perish.uk'\nbinaries = ['simplex']\ntargets = ['x86_64-unknown-linux-gnu']\n";

fn plant(root: &Path, path: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
}

fn decode(root: &Path, text: &str) -> Result<Spec, String> {
    Spec::decode(root, &format!("{HEAD}{text}"), "fixture")
}

#[test]
fn lemma() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    plant(root, "simplex.toml");
    plant(root, "lemmas/core/simplex.toml");
    plant(root, "lemmas/text.scan2/simplex.toml");
    let spec = decode(root, LEMMAS).unwrap();
    assert!(spec.attached());
    assert!(!spec.binary());
    assert!(spec.target.is_empty());
    fs::write(root.join("plumb.toml"), format!("{HEAD}{LEMMAS}")).unwrap();
    let report = Root(root).release();
    assert!(report.refusal.is_none());
    assert!(report.attachments.contains("simplex"));
    assert!(report.widths.is_empty());
    plant(root, "apps/simplex/main.sx");
    let spec = decode(root, &format!("{APPS}{LEMMAS}registry = 'perish'\n")).unwrap();
    assert!(spec.binary());
    assert!(spec.attached());
}

#[test]
fn registry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    plant(root, "simplex.toml");
    for list in ["", "lemmas = []\n"] {
        let text = format!("[release.simplex]\n{list}registry = 'perish'\n");
        assert_eq!(
            decode(root, &text).unwrap_err(),
            "[release.simplex] registry requires non-empty lemmas"
        );
    }
    assert_eq!(
        decode(root, &format!("{LEMMAS}registry = 'elsewhere'\n")).unwrap_err(),
        "[release.simplex] unsupported registry elsewhere"
    );
}

#[test]
fn seats() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    plant(root, "simplex.toml");
    plant(root, "lemmas/core/simplex.toml");
    for name in [
        "",
        "Core",
        "1core",
        "core.2text",
        "core.",
        "core.text.more",
        "a-b",
        "../core",
        "é",
    ] {
        let text = format!("[release.simplex]\nlemmas = ['{name}']\n");
        assert!(
            decode(root, &text)
                .unwrap_err()
                .contains("invalid lemma name"),
            "{name}"
        );
    }
    let duplicate = "[release.simplex]\nlemmas = ['core', 'core']";
    assert!(
        decode(root, duplicate)
            .unwrap_err()
            .contains("duplicate lemma core")
    );
    let error = decode(root, LEMMAS).unwrap_err();
    assert!(error.contains("requires lemmas/text.scan2/simplex.toml"));
}

#[cfg(unix)]
#[test]
fn symlink() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    plant(root, "simplex.toml");
    plant(root, "lemmas/core/simplex.toml");
    let path = root.join("lemmas/core");
    std::os::unix::fs::symlink(path, root.join("lemmas/text.scan2")).unwrap();
    let error = decode(root, LEMMAS).unwrap_err();
    assert!(error.contains("requires lemmas/text.scan2/simplex.toml"));
}

#[test]
fn bootstrap() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    plant(root, "simplex.toml");
    plant(root, "lemmas/core/simplex.toml");
    plant(root, "lemmas/text.scan2/simplex.toml");
    for entry in [
        "bootstrap = true",
        "[release.simplex.seed.native]\nurl = 'https://example.invalid/seed'\ndigest = 'ignored'",
    ] {
        assert_eq!(
            decode(root, &format!("{LEMMAS}{entry}")).unwrap_err(),
            "[release.simplex] bootstrap and seed require declared binaries"
        );
    }
    plant(root, "Cargo.toml");
    assert!(
        decode(root, LEMMAS)
            .unwrap_err()
            .contains("forbids Cargo.toml")
    );
}
