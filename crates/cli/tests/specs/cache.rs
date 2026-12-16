use super::{Home, ORIGIN, Server, manifest, query, source};
use plumb::specs::{Binding, Session, Writer};
use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::Ordering;

#[test]
fn warm() {
    let server = Server::open();
    let digest = server.publish("v1.0.0", &source("offline\n"));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    std::fs::write(
        dir.path().join("plumb.toml"),
        format!("[identity]\nns='plumb'\n[release.specs]\nsource='{ORIGIN}'\nversion='v1.0.0'\n"),
    )
    .unwrap();
    let home = Home(dir.path());
    let cache = home.cache();
    let fetch = |url: &str| server.routed(ORIGIN, url);
    let session = Session::new(ORIGIN, &cache, &fetch);
    let baseline = query("v1.0.0", Vec::new());
    let world = session.load("plumb", &baseline, false).unwrap();
    let seen = server.gets.load(Ordering::Relaxed);
    let args = ["specs", "pull", root, "--json"];
    for _ in 0..2 {
        assert!(home.read(&args).contains(&world.digest));
    }
    assert_eq!(server.gets.load(Ordering::Relaxed), seen);

    let object = cache.join("blob/v1/objects").join(digest);
    std::fs::remove_file(&object).unwrap();
    let missing = home.anonymous(&args);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("spec cache missed"));

    std::fs::write(object, b"tampered").unwrap();
    let invalid = home.anonymous(&args);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("spec digest mismatch"));
    assert_eq!(server.gets.load(Ordering::Relaxed), seen);
    session.load("plumb", &baseline, true).expect("repair");
    assert!(home.read(&args).contains(&world.digest));
    server.stop();
}

#[test]
fn tampered() {
    let server = Server::open();
    server.publish("v1.0.0", &source("offline\n"));
    let control = server.control();
    let writer = Writer::new(&control);
    let added = BTreeMap::from([("unit/added.sx".into(), b"added\n".to_vec())]);
    let lodged = writer.lodge("plumb", 9, &added, None).expect("lodge");
    let binding = Binding {
        number: 9,
        generation: &lodged.generation,
        sequence: 1,
        version: "v1.0.0",
    };
    writer.merge("plumb", &binding).expect("merge");

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    let manifest = dir.path().join("plumb.toml");
    let original =
        format!("[identity]\nns='plumb'\n[release.specs]\nsource='{ORIGIN}'\nversion='v1.0.0'\n");
    fs::write(&manifest, &original).unwrap();
    let home = Home(dir.path());
    let cache = home.cache();
    let fetch = |url: &str| server.routed(ORIGIN, url);
    let session = Session::new(ORIGIN, &cache, &fetch);
    let world = session
        .load("plumb", &query("v1.0.0", Vec::new()), false)
        .expect("warm");
    assert!(world.files.contains_key("unit/added.sx"));

    let slot = cache
        .join("index")
        .join(plumb::specs::digest(ORIGIN.as_bytes()))
        .join("plumb/v1.0.0/standing.json");
    let saved = fs::read(&slot).expect("standing");
    let mut record: serde_json::Value = serde_json::from_slice(&saved).expect("json");
    assert_eq!(record["tip"], 2);
    record["tip"] = serde_json::json!(1);
    fs::write(&slot, serde_json::to_vec(&record).unwrap()).expect("tamper");

    let pulled = home.anonymous(&["specs", "pull", root, "--json"]);
    assert!(!pulled.status.success());
    assert!(
        String::from_utf8_lossy(&pulled.stderr).contains("spec cache digest mismatch"),
        "{pulled:?}"
    );

    let folded = home.anonymous(&["specs", "fold", root, "--version", "v1.0.1", "--bind"]);
    assert!(!folded.status.success());
    assert!(
        String::from_utf8_lossy(&folded.stderr).contains("spec cache digest mismatch"),
        "{folded:?}"
    );
    assert_eq!(fs::read_to_string(&manifest).unwrap(), original);

    fs::write(&slot, &saved).expect("restore");
    let output = home.read(&[
        "specs",
        "fold",
        root,
        "--version",
        "v1.0.1",
        "--bind",
        "--json",
    ]);
    assert!(output.contains("unit/added.sx"), "{output}");
    let updated = fs::read_to_string(&manifest).unwrap();
    let target = plumb::specs::declare(&updated).unwrap().unwrap();
    assert_eq!(target.version.as_deref(), Some("v1.0.1"));
    server.stop();
}

#[test]
fn isolated() {
    let left = Server::open();
    let right = Server::open();
    left.publish("v1.0.0", &source("alpha\n"));
    right.publish("v1.0.0", &source("beta\n"));

    let alpha = "https://specs.plumb.alpha.example";
    let beta = "https://specs.plumb.beta.example";
    let dir = tempfile::tempdir().expect("home");
    let home = Home(dir.path());
    let cache = home.cache();
    let standing = query("v1.0.0", Vec::new());
    let one = |url: &str| left.routed(alpha, url);
    let two = |url: &str| right.routed(beta, url);

    let first = Session::new(alpha, &cache, &one)
        .load("plumb", &standing, false)
        .expect("alpha");
    let seen = left.gets.load(Ordering::Relaxed);
    assert!(seen >= 2, "{seen}");

    let second = Session::new(beta, &cache, &two)
        .load("plumb", &standing, false)
        .expect("beta");
    assert_ne!(second.digest, first.digest);
    assert!(right.gets.load(Ordering::Relaxed) >= 2);
    let refreshed = Session::new(beta, &cache, &two)
        .load("plumb", &standing, true)
        .expect("refresh beta");
    assert_eq!(refreshed.digest, second.digest);

    let root = tempfile::tempdir().expect("root");
    let seat = root.path().to_str().unwrap();
    manifest(root.path(), alpha);
    let shown = home.read(&["specs", "pull", seat, "--version", "v1.0.0", "--json"]);
    assert!(shown.contains(&first.digest));
    assert_eq!(left.gets.load(Ordering::Relaxed), seen);

    manifest(root.path(), beta);
    let switched = home.read(&["specs", "pull", seat, "--version", "v1.0.0", "--json"]);
    assert!(switched.contains(&second.digest));

    left.stop();
    right.stop();
}
