use super::{Home, ORIGIN, Server, query, source};
use plumb::specs::Session;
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
    let baseline = query("v1.0.0", None);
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
