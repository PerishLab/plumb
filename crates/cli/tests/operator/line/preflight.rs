use super::fixture::{Rig, git, installed, workspace};

#[test]
fn initial() {
    let rig = Rig::new();
    let work = rig.work();
    let peer = rig.peer();
    rig.write(
        &work,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\nbinaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n",
    );
    rig.commit(&work, "init");
    rig.push(&work, "HEAD:refs/heads/main");

    git(&peer, &["fetch", "-q", "origin", "main"]);
    git(&peer, &["checkout", "-q", "-B", "main", "FETCH_HEAD"]);
    rig.write(&peer, "note.txt", "ahead on remote only\n");
    let head = rig.commit(&peer, "remote ahead");
    rig.push(&peer, "HEAD:refs/heads/main");

    let before = rig.snapshot();
    let (ok, report) = rig.json(&[]);
    assert!(ok, "{report}");
    assert!(report["previous"].is_null(), "{report}");
    assert_eq!(report["candidate"], head);
    assert_eq!(report["minimum"], "v0.1.0");
    assert_eq!(report["changes"], serde_json::json!([]));
    assert_eq!(report["needs_audit"], false);
    assert_eq!(report["conflicts"], serde_json::json!([]));
    assert_eq!(report["unknowns"], serde_json::json!([]));
    assert_eq!(rig.snapshot(), before, "preflight must never mutate repo");
}

#[test]
fn bootstrap() {
    let rig = Rig::new();
    let work = rig.work();
    rig.write(
        &work,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\nbinaries = [\"simplex\"]\n[release.simplex]\nbootstrap = true\n",
    );
    rig.write(
        &work,
        "simplex.toml",
        "schema = 'simplex.workspace/v1'\nlemmas = ['parcel']\n",
    );
    rig.write(&work, "lemmas/parcel/simplex.toml", "unreadable");
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    rig.write(&work, "lemmas/parcel/mark.sx", "stage one");
    rig.commit(&work, "next");
    rig.push(&work, "HEAD:refs/heads/main");

    let before = rig.snapshot();
    let (ok, report) = rig.json(&["--target", "v0.1.1"]);
    assert!(ok, "{report}");
    assert_eq!(report["previous"]["marker"], "v0.1.0");
    assert_eq!(report["minimum"], "v0.1.1");
    assert_eq!(report["changes"], serde_json::json!([]));
    assert_eq!(rig.snapshot(), before);
}

#[test]
fn evolution() {
    if !installed() {
        return;
    }
    let rig = Rig::new();
    let work = rig.work();
    let peer = rig.peer();
    workspace(&rig, &work);
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    git(&peer, &["fetch", "-q", "origin", "main"]);
    git(&peer, &["checkout", "-q", "-B", "main", "FETCH_HEAD"]);
    rig.write(
        &peer,
        "lemmas/inside/mark.sx",
        "pub fn mark(n: i64, m: i64) -> i64 {\n    n + m\n}\n",
    );
    rig.write(&peer, "lemmas/unused/mark.sx", "unbuildable");
    rig.write(
        &peer,
        "lemmas/parcel/mark.sx",
        "pub fn mark(n: i64) -> i64 {\n    n + 2\n}\n",
    );
    rig.commit(&peer, "private body");
    rig.push(&peer, "HEAD:refs/heads/main");

    let before = rig.snapshot();
    let (ok, patch) = rig.json(&["--target", "v0.1.1"]);
    assert!(ok, "{patch}");
    assert_eq!(patch["minimum"], "v0.1.1");
    assert_eq!(patch["changes"], serde_json::json!([]));
    assert_eq!(rig.snapshot(), before, "zero write on patch preflight");

    rig.write(
        &peer,
        "lemmas/parcel/mark.sx",
        "pub fn mark(n: i64, m: i64) -> i64 {\n    n + m\n}\n",
    );
    rig.commit(&peer, "public api break");
    rig.push(&peer, "HEAD:refs/heads/main");

    let (ok, refused) = rig.json(&["--target", "v0.1.1"]);
    assert!(!ok, "{refused}");
    assert_eq!(refused["minimum"], "v0.2.0");
    assert_eq!(refused["changes"][0]["scope"], "perish");
    assert_eq!(refused["changes"][0]["name"], "parcel");
    assert!(refused["changes"][0]["api"]["before"].is_string());
    assert!(refused["changes"][0]["api"]["after"].is_string());
    assert!(
        refused["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item
                .as_str()
                .unwrap()
                .contains("release.simplex-seal-boundary")),
        "{refused}"
    );
    let (ok, minor) = rig.json(&["--target", "v0.2.0"]);
    assert!(ok, "{minor}");
    assert_eq!(rig.snapshot(), before, "zero write on breaking preflight");

    rig.write(
        &peer,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\n[release.simplex]\nlemmas = []\n",
    );
    rig.commit(&peer, "remove lemma");
    rig.push(&peer, "HEAD:refs/heads/main");

    let (ok, removed) = rig.json(&["--target", "v0.1.1"]);
    assert!(!ok, "{removed}");
    assert_eq!(removed["minimum"], "v0.2.0");
    assert_eq!(removed["changes"][0]["removed"], true);
    let (ok, admitted) = rig.json(&["--target", "v0.2.0"]);
    assert!(ok, "{admitted}");
    assert_eq!(rig.snapshot(), before);
}

#[test]
fn retire() {
    let rig = Rig::new();
    let work = rig.work();
    rig.write(
        &work,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\nbinaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.specs]\nsource = \"https://specs.probe.perish.uk\"\nversion = \"v0.1.0\"\n",
    );
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    let (ok, discover) = rig.json(&["--retire", "unit/old.sx"]);
    assert!(ok, "{discover}");
    assert_eq!(discover["minimum"], "v0.2.0");
    assert_eq!(discover["needs_audit"], true);

    let (ok, patch) = rig.json(&["--retire", "unit/old.sx", "--target", "v0.1.1"]);
    assert!(!ok, "{patch}");
    assert_eq!(patch["needs_audit"], true);

    let (ok, unaudited) = rig.json(&["--retire", "unit/old.sx", "--target", "v0.2.0"]);
    assert!(!ok, "{unaudited}");
    assert_eq!(unaudited["needs_audit"], true);
    assert!(
        unaudited["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item.as_str().unwrap().contains("audit record")),
        "{unaudited}"
    );

    let (ok, audited) = rig.json(&[
        "--retire",
        "unit/old.sx",
        "--target",
        "v0.2.0",
        "--audit",
        "retired legacy contract",
    ]);
    assert!(ok, "{audited}");
    assert_eq!(audited["needs_audit"], true);
    assert_eq!(audited["conflicts"], serde_json::json!([]));
}

#[test]
fn closed() {
    let rig = Rig::new();
    let work = rig.work();
    workspace(&rig, &work);
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    let (ok, missing) = rig.json(&["--remote", "missing"]);
    assert!(!ok, "{missing}");
    assert!(!missing["unknowns"].as_array().unwrap().is_empty());

    let (ok, bad) = rig.json(&["--candidate", "no-such-ref"]);
    assert!(!ok, "{bad}");
    assert!(!bad["unknowns"].as_array().unwrap().is_empty());

    let empty = tempfile::tempdir().expect("path");
    let output = super::command::plumb(&work, &["release", "preflight", "--json"])
        .env("SIMPLEX_HOME", rig.home())
        .env("PATH", empty.path())
        .output()
        .expect("plumb");
    assert!(!output.status.success());
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("json without simplex");
    assert!(
        !parsed["unknowns"].as_array().unwrap().is_empty(),
        "{parsed}"
    );
}
