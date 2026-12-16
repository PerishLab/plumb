use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn put(root: &Path, path: &str, bytes: &[u8]) {
    let target = root.join(path);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, bytes).unwrap();
}

fn transport(root: &Path, home: &Path, simplex: &Path, args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(["cache", "transport", "--json"])
        .args(args)
        .arg(root)
        .env("PLUMB_HOME", home)
        .env("SIMPLEX_HOME", simplex)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .env_remove("SCCACHE_DIR")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn workspace(cargo: bool) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "-q", "-b", "main"]);
    git(
        root.path(),
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/Example/sx.git",
        ],
    );
    put(
        root.path(),
        "simplex.toml",
        b"schema = \"simplex.workspace/v1\"\n",
    );
    put(root.path(), "plumb.toml", b"[identity]\nns = \"sx\"\n");
    if cargo {
        put(
            root.path(),
            "Cargo.toml",
            b"[package]\nname = \"sx\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        put(root.path(), "src/lib.rs", b"pub fn ok() {}\n");
        let status = Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(root.path())
            .status()
            .unwrap();
        assert!(status.success());
    }
    git(root.path(), &["add", "."]);
    root
}

#[test]
fn pure() {
    let root = workspace(false);
    let home = tempfile::tempdir().unwrap();
    let writer = tempfile::tempdir().unwrap();
    let declared = transport(root.path(), home.path(), writer.path(), &[]);
    let paths = declared["paths"].as_array().unwrap();
    assert_eq!(paths.len(), 1);
    let parcel = PathBuf::from(paths[0].as_str().unwrap());
    assert_eq!(declared["populated"], false);
    assert_eq!(declared["receipt"]["cargo"], false);
    assert_eq!(declared["receipt"]["specs"], false);

    let payload = b"verified simplex spec archive";
    let sha = plumb::specs::digest(payload);
    put(
        writer.path(),
        &format!("cache/specs/blob/v1/objects/{sha}"),
        payload,
    );
    put(
        writer.path(),
        "cache/specs/seal/origin/v1/sx/baselines/v1.0.0.json",
        b"{\"schema\":\"specs.seal/v1\"}",
    );
    put(
        writer.path(),
        "cache/specs/index/standing.json",
        b"malformed index",
    );

    let saved = transport(root.path(), home.path(), writer.path(), &["--save"]);
    assert_eq!(saved["populated"], true);
    assert_eq!(saved["receipt"]["specs"], true);
    assert_eq!(saved["receipt"]["cargo"], false);
    assert!(parcel.is_file());

    let reader = tempfile::tempdir().unwrap();
    let restored = transport(root.path(), home.path(), reader.path(), &["--restore"]);
    assert_eq!(restored["populated"], true);
    assert_eq!(restored["receipt"]["specs"], true);
    assert_eq!(
        std::fs::read(
            reader
                .path()
                .join(format!("cache/specs/blob/v1/objects/{sha}"))
        )
        .unwrap(),
        payload
    );
    assert!(!reader.path().join("cache/specs/seal").exists());
    assert!(!reader.path().join("cache/specs/index").exists());
}

#[test]
fn stale() {
    let root = workspace(false);
    let home = tempfile::tempdir().unwrap();
    let simplex = tempfile::tempdir().unwrap();
    let baseline = home.path().join("cache/transport/runtime-baseline.json");
    put(home.path(), "cache/transport/runtime-baseline.json", b"{}");
    assert!(baseline.is_file());
    transport(
        root.path(),
        home.path(),
        simplex.path(),
        &["--restore", "--fetch"],
    );
    assert!(
        !baseline.exists(),
        "absent fetch must invalidate prior runtime baseline"
    );

    put(home.path(), "cache/transport/runtime-baseline.json", b"{}");
    let output = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(["cache", "transport", "--json", "--restore", "--fetch"])
        .arg(root.path())
        .env("PLUMB_HOME", home.path())
        .env("SIMPLEX_HOME", simplex.path())
        .env("GH_TOKEN", "bad\ntoken")
        .env_remove("GITHUB_TOKEN")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(
        !baseline.exists(),
        "failed fetch must invalidate prior runtime baseline"
    );
}

#[test]
#[cfg(unix)]
fn readonly() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = workspace(false);
    let home = tempfile::tempdir().unwrap();
    let simplex = tempfile::tempdir().unwrap();
    let declared = transport(root.path(), home.path(), simplex.path(), &["--restore"]);
    let parcel = PathBuf::from(declared["paths"][0].as_str().unwrap());
    assert!(parcel.parent().unwrap().is_dir());

    let dir = home.path().join("cache/transport");
    let baseline = dir.join("runtime-baseline.json");
    put(home.path(), "cache/transport/runtime-baseline.json", b"{}");
    std::fs::set_permissions(&baseline, std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    if tempfile::NamedTempFile::new_in(&dir).is_ok() {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&baseline, std::fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }

    let marker = home.path().join("state/guard/runtime-baseline.stale");
    for token in [None, Some("bad\ntoken")] {
        let _ = std::fs::remove_file(&marker);
        let mut command = Command::new(env!("CARGO_BIN_EXE_plumb"));
        command
            .args(["cache", "transport", "--json", "--restore", "--fetch"])
            .arg(root.path())
            .env("PLUMB_HOME", home.path())
            .env("SIMPLEX_HOME", simplex.path())
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN");
        if let Some(token) = token {
            command.env("GH_TOKEN", token);
        }
        let output = command.output().unwrap();
        assert!(output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("cannot invalidate stale runtime baseline")
        );
        assert!(marker.is_file());
    }

    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&baseline, std::fs::Permissions::from_mode(0o644)).unwrap();
}

#[test]
fn tampered() {
    let root = workspace(false);
    let home = tempfile::tempdir().unwrap();
    let writer = tempfile::tempdir().unwrap();
    let bad = "a".repeat(64);
    put(
        writer.path(),
        &format!("cache/specs/blob/v1/objects/{bad}"),
        b"corrupted spec bytes",
    );
    let saved = transport(root.path(), home.path(), writer.path(), &["--save"]);
    assert_eq!(saved["receipt"]["specs"], true);

    let reader = tempfile::tempdir().unwrap();
    let restored = transport(root.path(), home.path(), reader.path(), &["--restore"]);
    assert_eq!(restored["populated"], false);
    assert_eq!(restored["receipt"]["specs"], false);
    assert!(
        !reader
            .path()
            .join(format!("cache/specs/blob/v1/objects/{bad}"))
            .exists()
    );
}

#[test]
fn mixed() {
    let root = workspace(true);
    let home = tempfile::tempdir().unwrap();
    let writer = tempfile::tempdir().unwrap();
    put(home.path(), "cache/compiler/entry", b"compiled");
    let payload = b"mixed workspace spec object";
    let sha = plumb::specs::digest(payload);
    put(
        writer.path(),
        &format!("cache/specs/blob/v1/objects/{sha}"),
        payload,
    );
    let saved = transport(root.path(), home.path(), writer.path(), &["--save"]);
    assert_eq!(saved["receipt"]["compiler"], true);
    assert_eq!(saved["receipt"]["specs"], true);

    std::fs::remove_dir_all(home.path().join("cache/compiler")).unwrap();
    let reader = tempfile::tempdir().unwrap();
    let restored = transport(root.path(), home.path(), reader.path(), &["--restore"]);
    assert_eq!(restored["receipt"]["compiler"], true);
    assert_eq!(restored["receipt"]["specs"], true);
    assert_eq!(
        std::fs::read(
            reader
                .path()
                .join(format!("cache/specs/blob/v1/objects/{sha}"))
        )
        .unwrap(),
        payload
    );
}
