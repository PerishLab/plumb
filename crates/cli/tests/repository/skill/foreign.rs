use super::fixture::{Harness, authority, depot, seed};
use std::fs;

const CLOSED: &str = "http://127.0.0.1:1";

#[test]
fn invalid() {
    let dir = tempfile::tempdir().expect("dir");
    let data = dir.path().join("data");
    let user = dir.path().join("user");
    let harness = Harness {
        data: &data,
        user: &user,
        source: CLOSED,
        releases: CLOSED,
        path: None,
    };
    for bad in ["Foo", "../x", "a_b", "bad name"] {
        let output = harness.run(&["skill", "--product", bad, "list"]);
        assert_eq!(output.status.code(), Some(1), "{bad}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("plumb skill:"), "{stderr}");
    }
}

#[test]
fn native() {
    let dir = tempfile::tempdir().expect("dir");
    let data = dir.path().join("data");
    let user = dir.path().join("user");
    fs::create_dir_all(user.join(".claude/skills")).expect("claude");
    let running = plumb::version!("PLUMB");
    let source = depot(&[seed("plumb", "stable", running, b"# plumb\n")]);
    let harness = Harness {
        data: &data,
        user: &user,
        source: &source,
        releases: CLOSED,
        path: None,
    };

    let installed = harness.run(&["skill", "--product", "plumb", "install"]);
    assert!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );
    assert!(data.join("state/skills.json").is_file());
    assert!(!data.join("state/skills").exists());

    let mismatch = harness.run(&[
        "skill",
        "--product",
        "plumb",
        "status",
        "--version",
        "v9.9.9",
    ]);
    assert_eq!(mismatch.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("plumb skill:"));
}

#[test]
fn isolated() {
    let dir = tempfile::tempdir().expect("dir");
    let data = dir.path().join("data");
    let user = dir.path().join("user");
    let empty = dir.path().join("empty");
    fs::create_dir_all(user.join(".claude/skills")).expect("claude");
    fs::create_dir_all(&empty).expect("empty");
    let running = plumb::version!("PLUMB");
    let source = depot(&[
        seed("plumb", "stable", running, b"# plumb\n"),
        seed("simplex", "stable", "v0.9.0", b"# simplex\n"),
    ]);
    let online = Harness {
        data: &data,
        user: &user,
        source: &source,
        releases: CLOSED,
        path: Some(&empty),
    };

    assert!(online.run(&["skill", "install"]).status.success());
    let before = fs::read_to_string(data.join("state/skills.json")).expect("plumb ledger");

    let installed = online.run(&[
        "skill",
        "--product",
        "simplex",
        "install",
        "--version",
        "v0.9.0",
    ]);
    assert!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );
    assert!(user.join(".claude/skills/simplex/SKILL.md").is_file());
    assert!(data.join("state/skills/simplex.json").is_file());
    assert_eq!(
        fs::read_to_string(data.join("state/skills.json")).expect("after"),
        before
    );

    let first = online.run(&[
        "skill",
        "--product",
        "simplex",
        "status",
        "--version",
        "v0.9.0",
        "--json",
    ]);
    let second = online.run(&[
        "skill",
        "status",
        "--product",
        "simplex",
        "--version",
        "v0.9.0",
        "--json",
    ]);
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(first.stdout, second.stdout);
    let json: serde_json::Value = serde_json::from_slice(&first.stdout).expect("status json");
    assert_eq!(json["target"]["version"], "v0.9.0");
    assert_eq!(json["seats"][0]["state"], "current");

    let absent = online.run(&[
        "skill",
        "--product",
        "simplex",
        "status",
        "--version",
        "v0.8.0",
    ]);
    assert_eq!(absent.status.code(), Some(1));

    let offline = Harness {
        source: CLOSED,
        ..online
    };
    let listed = offline.run(&["skill", "--product", "simplex", "list"]);
    assert!(listed.status.success());
    let text = String::from_utf8_lossy(&listed.stdout);
    assert!(
        text.contains("v0.9.0") && text.contains("simplex"),
        "{text}"
    );

    let removed = offline.run(&["skill", "--product", "simplex", "uninstall"]);
    assert!(removed.status.success());
    assert!(!user.join(".claude/skills/simplex").exists());
    assert!(user.join(".claude/skills/plumb/SKILL.md").is_file());
    assert_eq!(
        fs::read_to_string(data.join("state/skills.json")).expect("kept"),
        before
    );
}

#[cfg(unix)]
#[test]
fn probed() {
    let dir = tempfile::tempdir().expect("dir");
    let data = dir.path().join("data");
    let user = dir.path().join("user");
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let source = depot(&[seed("simplex", "stable", "v0.9.0", b"# simplex\n")]);
    let pointer = authority(
        r#"{"schema":1,"product":"simplex","channel":"stable","releaseVersion":"v0.9.0"}"#,
    );

    let tool = bin.join("simplex");
    plumb::testing::executable(&tool, "#!/bin/sh\nprintf 'simplex 0.9.0\\n'\n");
    let output = Harness {
        data: &data,
        user: &user,
        source: &source,
        releases: CLOSED,
        path: Some(&bin),
    }
    .run(&["skill", "--product", "simplex", "status", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(json["target"]["version"], "v0.9.0");

    let fail = dir.path().join("fail");
    fs::create_dir_all(&fail).expect("fail");
    plumb::testing::executable(&fail.join("simplex"), "#!/bin/sh\necho bad >&2\nexit 1\n");
    let broken = Harness {
        data: &data,
        user: &user,
        source: &source,
        releases: &pointer,
        path: Some(&fail),
    }
    .run(&["skill", "--product", "simplex", "status", "--json"]);
    assert_eq!(broken.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&broken.stderr).contains("plumb skill:"));
}

#[test]
fn fallback() {
    let dir = tempfile::tempdir().expect("dir");
    let data = dir.path().join("data");
    let user = dir.path().join("user");
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).expect("empty");
    let source = depot(&[seed("simplex", "stable", "v0.9.0", b"# simplex\n")]);
    let pointer = authority(
        r#"{"schema":1,"product":"simplex","channel":"stable","releaseVersion":"v0.9.0"}"#,
    );

    let output = Harness {
        data: &data,
        user: &user,
        source: &source,
        releases: &pointer,
        path: Some(&empty),
    }
    .run(&["skill", "status", "--product", "simplex", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(json["target"]["version"], "v0.9.0");

    let absent = authority(
        r#"{"schema":1,"product":"simplex","channel":"stable","releaseVersion":"v0.8.0"}"#,
    );
    let refused = Harness {
        data: &data,
        user: &user,
        source: &source,
        releases: &absent,
        path: Some(&empty),
    }
    .run(&["skill", "--product", "simplex", "status"]);
    assert_eq!(refused.status.code(), Some(1));
}
