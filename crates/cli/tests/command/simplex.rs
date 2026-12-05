use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Plumb",
            "-c",
            "user.email=plumb@example.invalid",
        ])
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn plant(root: &Path) {
    std::fs::write(root.join("simplex.toml"), "").unwrap();
    std::fs::create_dir_all(root.join("apps/simplex")).unwrap();
    std::fs::write(root.join("apps/simplex/main.sx"), "").unwrap();
    std::fs::create_dir_all(root.join("lemmas/compiler/cli")).unwrap();
    std::fs::write(root.join("lemmas/compiler/cli/process.sx"), "").unwrap();
    std::fs::write(root.join("CHANGELOG.md"), "notes\n").unwrap();
    std::fs::write(
        root.join("plumb.toml"),
        "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = [\"simplex\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\nbootstrap = true\n",
    )
    .unwrap();
}

fn invoke(root: &Path, args: &[&str]) -> (i32, String, String) {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(args)
        .current_dir(root)
        .env("PLUMB_HOME", home.path())
        .env("PLUMB_FAMILY_WIDTHS", home.path().join("widths.json"))
        .output()
        .expect("plumb");
    (
        output.status.code().unwrap_or(2),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn lifecycle() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    plant(root);
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "simplex"]);
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/PerishLab/simplex.git",
        ],
    );
    let (code, body, error) = invoke(root, &["doctor", "--json", root.to_str().unwrap()]);
    assert!(error.is_empty() || !error.contains("Cargo.toml"), "{error}");
    let report: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let findings = report["findings"].as_array().cloned().unwrap_or_default();
    for finding in &findings {
        let evidence = finding["evidence"].as_str().unwrap_or("");
        assert!(!evidence.contains("Cargo.toml without target"), "{body}");
        assert!(!evidence.contains("require a Cargo library"), "{body}");
        assert!(!evidence.contains("[release.simplex]"), "{body}");
    }
    let ships = report["shape"]["publishes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let named: Vec<&str> = ships.iter().filter_map(Value::as_str).collect();
    assert!(
        named.contains(&"binary") && named.contains(&"simplex"),
        "{body} code={code}"
    );
    let (_, _, owed) = invoke(root, &["release", "owed"]);
    assert!(!owed.contains("Cargo.toml"), "{owed}");
    assert!(!owed.contains("skill lodged"), "{owed}");
}
