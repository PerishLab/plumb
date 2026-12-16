use super::{Home, ORIGIN, Server, source};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;

fn git(cwd: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=Plumb",
            "-c",
            "user.email=plumb@example.invalid",
        ])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn installed() -> bool {
    Command::new("simplex")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

fn setup(root: &Path) -> String {
    let manifest = format!(
        "[identity]\nns = \"plumb\"\n\n[release]\nauthority = \"https://releases.plumb.perish.uk\"\n\n[release.simplex]\nlemmas = [\"parcel\"]\n\n[release.specs]\nsource = \"{ORIGIN}\"\nversion = \"v0.1.0\"\n"
    );
    std::fs::write(root.join("plumb.toml"), &manifest).expect("manifest");
    std::fs::write(
        root.join("simplex.toml"),
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\n",
    )
    .expect("workspace");
    let parcel = root.join("lemmas/parcel");
    std::fs::create_dir_all(&parcel).expect("parcel");
    std::fs::write(
        parcel.join("simplex.toml"),
        "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"parcel\"\nversion = \"0.0.0\"\nchannel = \"stable\"\n",
    )
    .expect("lemma");
    std::fs::write(
        parcel.join("mark.sx"),
        "pub fn mark(n: i64) -> i64 {\n    n + 1\n}\n",
    )
    .expect("source");
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "v0.1.0"]);
    git(root, &["tag", "-a", "v0.1.0", "-m", "v0.1.0"]);
    manifest
}

#[test]
fn publish() {
    if !installed() {
        return;
    }
    let server = Server::open();
    server.publish("v0.1.0", &source("baseline\n"));
    server.mark.store(false, Ordering::Relaxed);
    server.gets.store(0, Ordering::Relaxed);

    let dir = tempfile::tempdir().expect("home");
    let home = Home(dir.path());
    let root = tempfile::tempdir().expect("root");
    let manifest = setup(root.path());

    std::fs::write(
        root.path().join("lemmas/parcel/mark.sx"),
        "pub fn mark(n: i64, m: i64) -> i64 {\n    n + m\n}\n",
    )
    .expect("break");
    git(root.path(), &["add", "."]);
    git(root.path(), &["commit", "-q", "-m", "public api break"]);

    let seat = root.path().to_str().expect("utf8");
    let refused = home.raw(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--from",
            "v0.1.0",
            "--to",
            "v0.1.1",
            "--publish",
            "--bind",
        ],
    );
    assert!(!refused.status.success(), "patch fold must refuse");
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("release.simplex-seal-boundary"),
        "expected seal boundary error: {error}"
    );
    assert!(
        !server.mark.load(Ordering::Relaxed),
        "must not write remote baseline on seal refusal"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("plumb.toml")).expect("read"),
        manifest,
        "must not mutate plumb.toml on seal refusal"
    );

    let admitted = home.raw(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--from",
            "v0.1.0",
            "--to",
            "v0.2.0",
            "--audit",
            "public api bump",
            "--publish",
            "--bind",
        ],
    );
    assert!(
        admitted.status.success(),
        "minor fold must succeed: {}",
        String::from_utf8_lossy(&admitted.stderr)
    );
    assert!(server.mark.load(Ordering::Relaxed));
    let updated = std::fs::read_to_string(root.path().join("plumb.toml")).expect("read");
    assert!(updated.contains("v0.2.0"), "{updated}");
    server.stop();
}
