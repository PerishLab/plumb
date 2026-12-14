use super::{Home, ORIGIN, Server};
use plumb::specs::{Seal, Session};
use std::collections::BTreeMap;
use std::fs;

fn baseline() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("unit/keep.sx".into(), b"keep\n".to_vec()),
        ("unit/retire-a.sx".into(), b"retire-a\n".to_vec()),
        ("unit/retire-b.sx".into(), b"retire-b\n".to_vec()),
        ("unit/shared.sx".into(), b"shared\n".to_vec()),
    ])
}

#[test]
fn rollover() {
    let server = Server::open();
    server.publish("v1.0.0", &baseline());

    let dir = tempfile::tempdir().unwrap();
    let home = Home(dir.path());
    let root = tempfile::tempdir().unwrap();
    let manifest = root.path().join("plumb.toml");
    fs::write(
        &manifest,
        format!("[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"{ORIGIN}\"\nversion = \"v1.0.0\"\n"),
    )
    .unwrap();
    let seat = root.path().to_str().unwrap();

    let empty = home.raw(&server.endpoint, &["specs", "lodge", seat, "--issue", "5"]);
    assert!(!empty.status.success());

    let missing = home.raw(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "5",
            "--retire",
            "unit/does-not-exist.sx",
        ],
    );
    assert!(!missing.status.success());
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("unit/does-not-exist.sx"),
        "{missing:?}"
    );

    let pure = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "42",
            "--retire",
            "unit/retire-a.sx",
            "--bind",
        ],
    );
    assert!(pure.trim().starts_with("v1/plumb/issues/42/"));

    let mixed = tempfile::tempdir().unwrap();
    fs::create_dir_all(mixed.path().join("unit")).unwrap();
    fs::write(mixed.path().join("unit/added.sx"), b"added\n").unwrap();
    let lodged = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "9",
            "--dir",
            mixed.path().to_str().unwrap(),
            "--retire",
            "unit/retire-b.sx",
            "--bind",
        ],
    );
    assert!(lodged.trim().starts_with("v1/plumb/issues/9/"));

    let bound = fs::read_to_string(&manifest).unwrap();
    assert!(bound.find("9 = ").unwrap() < bound.find("42 = ").unwrap());
    let target = plumb::specs::declare(&bound).unwrap().unwrap();
    let fetch = |url: &str| server.routed(ORIGIN, url);
    let (_, world) = Session::new(ORIGIN, &home.cache(), &fetch)
        .declared(&target, &[], false)
        .unwrap();
    assert!(world.files.contains_key("unit/keep.sx"));
    assert!(world.files.contains_key("unit/added.sx"));
    assert!(!world.files.contains_key("unit/retire-a.sx"));
    assert!(!world.files.contains_key("unit/retire-b.sx"));

    let pulled = home.read(&["specs", "pull", seat, "--json"]);
    assert!(pulled.contains("unit/added.sx"), "{pulled}");
    assert!(!pulled.contains("unit/retire-a.sx"), "{pulled}");
    assert!(!pulled.contains("unit/retire-b.sx"), "{pulled}");

    let patch = home.raw(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--from",
            "v1.0.0",
            "--to",
            "v1.0.1",
            "--publish",
            "--bind",
        ],
    );
    assert!(!patch.status.success());

    let minor = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--from",
            "v1.0.0",
            "--to",
            "v1.1.0",
            "--audit",
            "retire legacy specs",
            "--publish",
            "--bind",
            "--json",
        ],
    );
    assert!(minor.contains("v1.1.0"), "{minor}");
    assert!(minor.contains("unit/retire-a.sx"), "{minor}");
    assert!(minor.contains("unit/retire-b.sx"), "{minor}");

    let text = fs::read_to_string(&manifest).unwrap();
    assert!(!text.contains("[release.specs.issues]"), "{text}");
    let target = plumb::specs::declare(&text).unwrap().unwrap();
    assert_eq!(target.version.as_deref(), Some("v1.1.0"));
    assert!(target.issues.is_empty());

    let bytes = server
        .routed(ORIGIN, &format!("{ORIGIN}/v1/plumb/baselines/v1.1.0.json"))
        .unwrap()
        .unwrap();
    let seal = Seal::parse(&bytes).unwrap();
    assert_eq!(seal.audit.as_deref(), Some("retire legacy specs"));
    assert_eq!(
        seal.folded.unwrap().retired,
        vec!["unit/retire-a.sx", "unit/retire-b.sx"]
    );

    let blank = tempfile::tempdir().unwrap();
    home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "100",
            "--dir",
            blank.path().to_str().unwrap(),
            "--retire",
            "unit/shared.sx",
            "--bind",
        ],
    );
    let major = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--version",
            "v2.0.0",
            "--audit",
            "major cleanup",
            "--publish",
            "--bind",
            "--json",
        ],
    );
    assert!(major.contains("v2.0.0"), "{major}");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(!text.contains("[release.specs.issues]"), "{text}");
    let target = plumb::specs::declare(&text).unwrap().unwrap();
    assert_eq!(target.version.as_deref(), Some("v2.0.0"));
    assert!(target.issues.is_empty());

    let bytes = server
        .routed(ORIGIN, &format!("{ORIGIN}/v1/plumb/baselines/v2.0.0.json"))
        .unwrap()
        .unwrap();
    let seal = Seal::parse(&bytes).unwrap();
    assert_eq!(seal.folded.unwrap().retired, vec!["unit/shared.sx"]);

    server.stop();
}

#[test]
fn conflict() {
    let server = Server::open();
    server.publish("v1.0.0", &baseline());

    let dir = tempfile::tempdir().unwrap();
    let home = Home(dir.path());
    let root = tempfile::tempdir().unwrap();
    let manifest = root.path().join("plumb.toml");
    fs::write(
        &manifest,
        format!("[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"{ORIGIN}\"\nversion = \"v1.0.0\"\n"),
    )
    .unwrap();
    let seat = root.path().to_str().unwrap();

    let units = tempfile::tempdir().unwrap();
    fs::create_dir_all(units.path().join("unit")).unwrap();
    fs::write(units.path().join("unit/shared.sx"), b"modified\n").unwrap();
    home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "12",
            "--dir",
            units.path().to_str().unwrap(),
            "--bind",
        ],
    );
    home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "25",
            "--retire",
            "unit/shared.sx",
            "--bind",
        ],
    );
    let before = fs::read_to_string(&manifest).unwrap();
    let output = home.raw(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--version",
            "v1.1.0",
            "--audit",
            "conflict",
            "--publish",
            "--bind",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("#12") && stderr.contains("#25") && stderr.contains("unit/shared.sx"),
        "{stderr}"
    );
    assert_eq!(fs::read_to_string(&manifest).unwrap(), before);
    server.stop();
}
