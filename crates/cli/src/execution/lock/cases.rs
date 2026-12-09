use super::*;
use serde_json::json;
use std::collections::BTreeSet;

fn repo() -> (tempfile::TempDir, String) {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    let body = "pub fn call() {}\n";
    std::fs::write(root.path().join("src/lib.rs"), body).unwrap();
    let git = |args: &[&str]| {
        let output = plumb::config::detached("git")
            .arg("-C")
            .arg(root.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "commit",
        "--no-gpg-sign",
        "-qm",
        "fixture",
    ]);
    let digest = format!("{:x}", Sha256::digest(body.as_bytes()));
    (root, digest)
}

fn item(target: Option<&str>, reference: &str, evidence: &str) -> String {
    let head = target
        .map(|value| format!("target = \"{value}\"\n"))
        .unwrap_or_default();
    format!(
        "[[guard.lock.review]]\n{head}reference = \"{reference}\"\nrole = \"carrier\"\nprotocol = \"p\"\nhold = \"h\"\nrelease = \"r\"\nverification = \"v\"\n[guard.lock.review.evidence]\n\"src/lib.rs\" = \"{evidence}\"\n"
    )
}

#[test]
fn declaration() {
    let (root, digest) = repo();
    let first = "1".repeat(64);
    let second = "2".repeat(64);
    let path = root.path().join("plumb.toml");

    let single = format!(
        "[guard.lock]\ntarget = \"x86_64-unknown-linux-gnu\"\nfeatures = [\"default\"]\n{}",
        item(None, &first, &digest)
    );
    std::fs::write(&path, single).unwrap();
    let held = review::Declaration::read(root.path()).unwrap();
    let value = serde_json::to_value(&held).unwrap();
    assert_eq!(value["target"], "x86_64-unknown-linux-gnu");
    assert!(value.get("targets").is_none());
    assert!(value["review"][0].get("target").is_none());

    let explicit = format!(
        "[guard.lock]\ntarget = \"x86_64-unknown-linux-gnu\"\nfeatures = [\"default\"]\n{}",
        item(Some("x86_64-unknown-linux-gnu"), &first, &digest)
    );
    std::fs::write(&path, explicit).unwrap();
    let held = review::Declaration::read(root.path()).unwrap();
    let value = serde_json::to_value(&held).unwrap();
    assert_eq!(value["review"][0]["target"], "x86_64-unknown-linux-gnu");

    let empty = "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \"x86_64-pc-windows-msvc\"]\nfeatures = [\"default\", \"all-features\"]\n";
    std::fs::write(&path, empty).unwrap();
    let held = review::Declaration::read(root.path()).unwrap();
    let value = serde_json::to_value(&held).unwrap();
    assert!(value.get("target").is_none());
    assert_eq!(
        value["targets"],
        json!(["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"])
    );
    assert!(held.review.is_empty());

    let multi = format!(
        "{empty}{}{}",
        item(Some("x86_64-unknown-linux-gnu"), &first, &digest),
        item(Some("x86_64-pc-windows-msvc"), &second, &digest)
    );
    std::fs::write(&path, multi).unwrap();
    let held = review::Declaration::read(root.path()).unwrap();
    assert!(held.contains("x86_64-unknown-linux-gnu"));
    assert!(held.contains("x86_64-pc-windows-msvc"));
    assert!(!held.contains("aarch64-apple-darwin"));
    let value = serde_json::to_value(&held).unwrap();
    assert!(value.get("target").is_none());
    assert_eq!(value["review"][1]["target"], "x86_64-pc-windows-msvc");
}

#[test]
fn rejected() {
    let (root, digest) = repo();
    let first = "a".repeat(64);
    let path = root.path().join("plumb.toml");
    let cases = [
        (
            "[guard.lock]\nfeatures = [\"default\"]\n".to_string(),
            "either target or targets",
        ),
        (
            "[guard.lock]\ntarget = \"x86_64-unknown-linux-gnu\"\ntargets = [\"x86_64-unknown-linux-gnu\"]\nfeatures = [\"default\"]\n".to_string(),
            "both target and targets",
        ),
        (
            "[guard.lock]\ntarget = \"\"\nfeatures = [\"default\"]\n".to_string(),
            "trimmed target triple",
        ),
        (
            "[guard.lock]\ntarget = \" x86_64-unknown-linux-gnu\"\nfeatures = [\"default\"]\n".to_string(),
            "trimmed target triple",
        ),
        (
            "[guard.lock]\ntarget = \"x86_64-unknown-linux-gnu \"\nfeatures = [\"default\"]\n".to_string(),
            "trimmed target triple",
        ),
        (
            "[guard.lock]\ntargets = []\nfeatures = [\"default\"]\n".to_string(),
            "must be nonempty",
        ),
        (
            "[guard.lock]\ntargets = [\" \"]\nfeatures = [\"default\"]\n".to_string(),
            "trimmed target triples",
        ),
        (
            "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \" x86_64-pc-windows-msvc\"]\nfeatures = [\"default\"]\n".to_string(),
            "trimmed target triples",
        ),
        (
            "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \"x86_64-unknown-linux-gnu\"]\nfeatures = [\"default\"]\n".to_string(),
            "repeats a target",
        ),
        (
            format!(
                "[guard.lock]\ntarget = \"x86_64-unknown-linux-gnu\"\nfeatures = [\"default\"]\n{}",
                item(Some("x86_64-pc-windows-msvc"), &first, &digest)
            ),
            "must match declared guard.lock target",
        ),
        (
            format!(
                "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \"x86_64-pc-windows-msvc\"]\nfeatures = [\"default\"]\n{}",
                item(None, &first, &digest)
            ),
            "requires an explicit target",
        ),
        (
            format!(
                "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \"x86_64-pc-windows-msvc\"]\nfeatures = [\"default\"]\n{}",
                item(Some("aarch64-apple-darwin"), &first, &digest)
            ),
            "not declared in guard.lock targets",
        ),
        (
            "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\"]\nfeatures = [\"default\"]\nextra = true\n".to_string(),
            "invalid guard.lock",
        ),
        (
            format!(
                "[guard.lock]\ntarget = \"x86_64-unknown-linux-gnu\"\nfeatures = [\"default\"]\n{}extra = true\n",
                item(None, &first, &digest)
            ),
            "invalid guard.lock",
        ),
    ];
    for (body, expected) in cases {
        std::fs::write(&path, &body).unwrap();
        let error = review::Declaration::read(root.path()).err().unwrap();
        assert!(error.contains(expected), "{body}\nactual: {error}");
    }
}

#[test]
fn filtered() {
    let (root, digest) = repo();
    let linux = "1".repeat(64);
    let windows = "2".repeat(64);
    let extra = "3".repeat(64);
    let path = root.path().join("plumb.toml");
    let body = format!(
        "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \"x86_64-pc-windows-msvc\"]\nfeatures = [\"default\"]\n{}{}",
        item(Some("x86_64-unknown-linux-gnu"), &linux, &digest),
        item(Some("x86_64-pc-windows-msvc"), &windows, &digest),
    );
    std::fs::write(&path, body).unwrap();
    let held = review::Declaration::read(root.path()).unwrap();

    judgment::admit(&held, "x86_64-pc-windows-msvc").unwrap();
    judgment::admit(&held, "x86_64-unknown-linux-gnu").unwrap();
    assert!(
        judgment::admit(&held, "aarch64-apple-darwin")
            .unwrap_err()
            .contains("actual compilation host")
    );

    let ok = vec![
        "cargo".into(),
        "--target".into(),
        "x86_64-pc-windows-msvc".into(),
    ];
    let wrong = vec![
        "cargo".into(),
        "--target".into(),
        "x86_64-unknown-linux-gnu".into(),
    ];
    judgment::target(&ok, "x86_64-pc-windows-msvc").unwrap();
    assert!(
        judgment::target(&wrong, "x86_64-pc-windows-msvc")
            .unwrap_err()
            .contains("actual compilation host")
    );

    let current = BTreeSet::from([windows.clone()]);
    judgment::compare(&current, &held.reviewed("x86_64-pc-windows-msvc")).unwrap();
    let other = BTreeSet::from([linux.clone()]);
    judgment::compare(&other, &held.reviewed("x86_64-unknown-linux-gnu")).unwrap();

    let missing = BTreeSet::from([windows, extra]);
    let error = judgment::compare(&missing, &held.reviewed("x86_64-pc-windows-msvc")).unwrap_err();
    assert!(error.contains("missing="), "{error}");
    let stale = BTreeSet::new();
    let error = judgment::compare(&stale, &held.reviewed("x86_64-pc-windows-msvc")).unwrap_err();
    assert!(error.contains("stale="), "{error}");

    std::fs::write(
        &path,
        "[guard.lock]\ntargets = [\"x86_64-unknown-linux-gnu\", \"x86_64-pc-windows-msvc\"]\nfeatures = [\"default\"]\n",
    )
    .unwrap();
    let empty = review::Declaration::read(root.path()).unwrap();
    let none = BTreeSet::new();
    judgment::compare(&none, &empty.reviewed("x86_64-pc-windows-msvc")).unwrap();
    judgment::compare(&none, &empty.reviewed("x86_64-unknown-linux-gnu")).unwrap();
}
