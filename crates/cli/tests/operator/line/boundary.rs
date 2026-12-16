use super::fixture::{git, installed};
use super::order::Hub;
use std::path::Path;

fn seed(root: &Path) {
    std::fs::write(
        root.join("plumb.toml"),
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\n[release.simplex]\nlemmas = [\"parcel\"]\n",
    )
    .expect("manifest");
    std::fs::write(
        root.join("simplex.toml"),
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\n",
    )
    .expect("workspace");
    let dir = root.join("lemmas/parcel");
    std::fs::create_dir_all(&dir).expect("parcel");
    std::fs::write(
        dir.join("simplex.toml"),
        "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"parcel\"\nversion = \"0.0.0\"\nchannel = \"stable\"\n",
    )
    .expect("lemma");
    std::fs::write(
        dir.join("mark.sx"),
        "pub fn mark(n: i64) -> i64 {\n    n + 1\n}\n",
    )
    .expect("source");
}

#[test]
fn open() {
    if !installed() {
        return;
    }
    let hub = Hub::new();
    let work = hub.work();
    seed(&work);
    git(&work, &["add", "."]);
    git(&work, &["commit", "-q", "-m", "v0.1.0"]);
    git(
        &work,
        &[
            "push",
            "-q",
            "../PerishLab/probe.git",
            "HEAD:refs/heads/main",
        ],
    );
    hub.mark("v0.1.0");

    std::fs::write(
        work.join("lemmas/parcel/mark.sx"),
        "pub fn mark(n: i64, m: i64) -> i64 {\n    n + m\n}\n",
    )
    .expect("break");
    git(&work, &["add", "."]);
    git(&work, &["commit", "-q", "-m", "public api break"]);
    git(
        &work,
        &[
            "push",
            "-q",
            "../PerishLab/probe.git",
            "HEAD:refs/heads/main",
        ],
    );

    let output = hub
        .command(&[
            "release",
            "open",
            "--version",
            "v0.1.1",
            "--successor",
            "deadbeef",
        ])
        .output()
        .expect("plumb");
    assert!(!output.status.success(), "open must refuse patch API break");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("release.simplex-seal-boundary"),
        "expected seal boundary error: {error}"
    );
    let refs = git(
        &work.parent().expect("parent").join("PerishLab/probe.git"),
        &["for-each-ref", "refs/heads/release/"],
    );
    assert!(refs.is_empty(), "must not push release branch: {refs}");
}

#[test]
fn added() {
    if !installed() {
        return;
    }
    let rig = super::fixture::Rig::new();
    let work = rig.work();
    super::fixture::workspace(&rig, &work);
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    rig.write(
        &work,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\n[release.simplex]\nlemmas = [\"parcel\", \"extra\"]\n",
    );
    rig.write(
        &work,
        "simplex.toml",
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\", \"inside\", \"unused\", \"extra\"]\n",
    );
    rig.write(
        &work,
        "lemmas/extra/simplex.toml",
        "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"extra\"\nversion = \"0.0.0\"\nchannel = \"stable\"\n",
    );
    rig.write(
        &work,
        "lemmas/extra/mark.sx",
        "pub fn extra(n: i64) -> i64 {\n    n\n}\n",
    );
    rig.commit(&work, "add lemma");
    rig.push(&work, "HEAD:refs/heads/main");

    let (ok, report) = rig.json(&["--target", "v0.1.1"]);
    assert!(!ok, "{report}");
    assert_eq!(report["minimum"], "v0.2.0");
    assert_eq!(report["changes"][0]["name"], "extra");
    assert_eq!(report["changes"][0]["added"], true);

    rig.push(&work, "HEAD:refs/heads/release/v0.2.0");
    rig.write(&work, "note.txt", "after branch\n");
    rig.commit(&work, "ahead");
    rig.push(&work, "HEAD:refs/heads/main");
    let (ok, conflict) = rig.json(&["--target", "v0.2.0"]);
    assert!(!ok, "{conflict}");
    assert_eq!(conflict["minimum"], "v0.2.1");
}

#[test]
fn steps() {
    let rig = super::fixture::Rig::new();
    let work = rig.work();
    rig.write(
        &work,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\nbinaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.specs]\nsource = \"https://specs.probe.perish.uk\"\nversion = \"v0.1.0\"\n",
    );
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    let (ok, trial) = rig.json(&["--target", "v0.1.1+trial"]);
    assert!(!ok, "{trial}");
    assert!(!trial["conflicts"].as_array().unwrap().is_empty());

    let (ok, ahead) = rig.json(&["--from", "v0.2.0"]);
    assert!(ok, "{ahead}");
    assert_eq!(ahead["minimum"], "v0.2.1");
    assert_eq!(ahead["needs_audit"], false);
    let (ok, accepted) = rig.json(&["--from", "v0.2.0", "--target", "v0.2.1"]);
    assert!(ok, "{accepted}");

    rig.push(&work, "HEAD:refs/heads/release/v0.1.1");
    rig.write(&work, "note.txt", "main moved\n");
    rig.commit(&work, "main ahead");
    rig.push(&work, "HEAD:refs/heads/main");

    let (ok, rolled) = rig.json(&[]);
    assert!(ok, "{rolled}");
    assert_eq!(rolled["minimum"], "v0.2.0");
    assert_eq!(rolled["needs_audit"], true);
    let (ok, skipped) = rig.json(&["--target", "v0.1.2"]);
    assert!(!ok, "{skipped}");
    let (ok, unaudited) = rig.json(&["--target", "v0.2.0"]);
    assert!(!ok, "{unaudited}");
    let (ok, audited) = rig.json(&["--target", "v0.2.0", "--audit", "skip open patch line"]);
    assert!(ok, "{audited}");

    rig.push(&work, "HEAD~1:refs/heads/release/v1.0.0");
    let (ok, exhausted) = rig.json(&[]);
    assert!(!ok, "{exhausted}");
    assert!(exhausted["minimum"].is_null(), "{exhausted}");
    assert!(!exhausted["conflicts"].as_array().unwrap().is_empty());
}

#[test]
fn advertised() {
    let rig = super::fixture::Rig::new();
    let work = rig.work();
    let peer = rig.peer();
    rig.write(
        &work,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\nbinaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n",
    );
    rig.commit(&work, "v0.1.0");
    rig.push(&work, "HEAD:refs/heads/main");
    rig.tag(&work, "v0.1.0");

    git(&peer, &["fetch", "-q", "origin", "main"]);
    git(&peer, &["checkout", "-q", "-B", "main", "FETCH_HEAD"]);
    rig.write(&peer, "remote.txt", "only on remote\n");
    let oid = rig.commit(&peer, "remote only");
    rig.push(&peer, "HEAD:refs/heads/main");

    let before = rig.snapshot();
    let (ok, report) = rig.json(&["--candidate", &oid, "--target", "v0.1.1"]);
    assert!(ok, "{report}");
    assert_eq!(report["candidate"], oid);
    assert_eq!(report["minimum"], "v0.1.1");
    assert_eq!(rig.snapshot(), before, "must resolve OID into Vault only");
}
