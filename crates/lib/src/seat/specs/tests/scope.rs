use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::session::{Query, Session};
use super::{Claim, ORIGIN, Seal, files, pack, placed, plant};

fn overlay(
    files: &BTreeMap<String, Vec<u8>>,
    generation: &str,
    sequence: u64,
    version: &str,
) -> (String, Vec<u8>, Vec<u8>) {
    let bundle = pack(files).expect("pack");
    let claim = Claim {
        ns: "plumb",
        generation,
        bundle: &bundle,
    };
    let mut seal = Seal::issue(&claim, 7).expect("issue");
    seal.kind = "overlay".into();
    seal.sequence = Some(sequence);
    seal.version = Some(version.to_string());
    let body = seal.encode().expect("encode");
    (bundle.digest, bundle.bytes, body)
}

fn baseline(
    files: &BTreeMap<String, Vec<u8>>,
    version: &str,
    prior: Option<&str>,
    audit: Option<&str>,
) -> (String, Vec<u8>, Vec<u8>) {
    let bundle = pack(files).expect("pack");
    let claim = Claim {
        ns: "plumb",
        generation: &bundle.digest,
        bundle: &bundle,
    };
    let body = Seal::baseline(&claim, version, prior, audit)
        .expect("seal")
        .encode()
        .expect("encode");
    (bundle.digest, bundle.bytes, body)
}

#[test]
fn refreshed() {
    let base = files("one\n");
    let (digest, bytes, seal) = baseline(&base, "v1.0.0", None, None);
    let mut map = BTreeMap::new();
    plant(&mut map, &format!("v1/objects/{digest}"), bytes);
    plant(&mut map, "v1/plumb/baselines/v1.0.0.json", seal);
    let generation = "a".repeat(64);
    let mut extra = base.clone();
    extra.insert("unit/next.sx".into(), b"next\n".to_vec());
    let (first, object, body) = overlay(&extra, &generation, 1, "v1.0.0");
    plant(&mut map, &format!("v1/objects/{first}"), object);
    plant(&mut map, "v1/plumb/overlays/v1.0.0/1.json", body);
    let map = RefCell::new(map);
    let fetch = |url: &str| Ok(map.borrow().get(url).cloned());
    let root = tempfile::tempdir().expect("cache");
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let query = Query {
        version: "v1.0.0".into(),
        issues: Vec::new(),
    };
    session.load("plumb", &query, false).expect("pull");
    let later = "c".repeat(64);
    let mut second = extra;
    second.insert("unit/mark.sx".into(), b"two\n".to_vec());
    let (digest, object, body) = overlay(&second, &later, 2, "v1.0.0");
    plant(
        &mut map.borrow_mut(),
        &format!("v1/objects/{digest}"),
        object,
    );
    plant(
        &mut map.borrow_mut(),
        "v1/plumb/overlays/v1.0.0/2.json",
        body,
    );
    let world = session.load("plumb", &query, true).expect("refresh");
    assert_eq!(world.files.get("unit/mark.sx").expect("mark"), b"two\n");
    assert_eq!(world.overlays, vec![1, 2]);
    let held = session.material("plumb", "v1.0.0", true).expect("fold");
    assert_eq!(held.overlays.len(), 2);
    let again = session.load("plumb", &query, true).expect("again");
    assert_eq!(again.digest, world.digest);
}

#[test]
fn scoped() {
    let mut base = files("one\n");
    let (digest, bytes, seal) = baseline(&base, "v1.0.0", None, None);
    let mut map = BTreeMap::new();
    plant(&mut map, &format!("v1/objects/{digest}"), bytes);
    plant(&mut map, "v1/plumb/baselines/v1.0.0.json", seal);
    base.insert("unit/next.sx".into(), b"next\n".to_vec());
    base.insert("unit/stale.sx".into(), b"stale\n".to_vec());
    let generation = "d".repeat(64);
    let (digest, bytes, body) = overlay(&base, &generation, 1, "v1.0.0");
    plant(&mut map, &format!("v1/objects/{digest}"), bytes);
    plant(&mut map, "v1/plumb/overlays/v1.0.0/1.json", body);
    let mut patch = files("one\n");
    patch.insert("unit/next.sx".into(), b"next\n".to_vec());
    let (digest, bytes, seal) = baseline(&patch, "v1.0.1", Some("v1.0.0"), None);
    plant(&mut map, &format!("v1/objects/{digest}"), bytes);
    plant(&mut map, "v1/plumb/baselines/v1.0.1.json", seal);
    let mut minor = BTreeMap::new();
    minor.insert("unit/next.sx".into(), b"next\n".to_vec());
    let (digest, bytes, seal) = baseline(&minor, "v1.1.0", Some("v1.0.0"), Some("contract"));
    plant(&mut map, &format!("v1/objects/{digest}"), bytes);
    plant(&mut map, "v1/plumb/baselines/v1.1.0.json", seal);
    let fetch = |url: &str| Ok(map.get(url).cloned());
    let root = tempfile::tempdir().expect("cache");
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let standing = Query {
        version: "v1.0.0".into(),
        issues: Vec::new(),
    };
    let world = session.load("plumb", &standing, false).expect("standing");
    assert_eq!(world.files.get("unit/stale.sx").expect("stale"), b"stale\n");
    let patch = Query {
        version: "v1.0.1".into(),
        issues: Vec::new(),
    };
    let folded = session.load("plumb", &patch, false).expect("patch");
    assert!(!folded.files.contains_key("unit/stale.sx"));
    assert_eq!(folded.files.get("unit/mark.sx").expect("mark"), b"one\n");
    assert!(folded.overlays.is_empty());
    let rolled = Query {
        version: "v1.1.0".into(),
        issues: Vec::new(),
    };
    let minor = session.load("plumb", &rolled, false).expect("minor");
    assert!(!minor.files.contains_key("unit/mark.sx"));
    assert!(!minor.files.contains_key("unit/stale.sx"));
    assert_eq!(minor.files.get("unit/next.sx").expect("next"), b"next\n");
    assert!(minor.overlays.is_empty());
}

#[test]
fn origins() {
    let alpha = "https://specs.plumb.alpha.example";
    let beta = "https://specs.plumb.beta.example";
    let mut map = BTreeMap::new();
    let (digest, bytes, seal) = baseline(&files("alpha\n"), "v1.0.0", None, None);
    placed(&mut map, alpha, &format!("v1/objects/{digest}"), bytes);
    placed(&mut map, alpha, "v1/plumb/baselines/v1.0.0.json", seal);
    let (digest, bytes, seal) = baseline(&files("beta\n"), "v1.0.0", None, None);
    placed(&mut map, beta, &format!("v1/objects/{digest}"), bytes);
    placed(&mut map, beta, "v1/plumb/baselines/v1.0.0.json", seal);
    let left = AtomicUsize::new(0);
    let right = AtomicUsize::new(0);
    let fetch = |url: &str| {
        if url.starts_with(alpha) {
            left.fetch_add(1, Ordering::Relaxed);
        } else if url.starts_with(beta) {
            right.fetch_add(1, Ordering::Relaxed);
        }
        Ok(map.get(url).cloned())
    };
    let root = tempfile::tempdir().expect("cache");
    let query = Query {
        version: "v1.0.0".into(),
        issues: Vec::new(),
    };
    let first = Session::new(alpha, root.path(), &fetch)
        .load("plumb", &query, false)
        .expect("alpha");
    assert_eq!(first.files.get("unit/mark.sx").expect("a"), b"alpha\n");
    let seen = left.load(Ordering::Relaxed);
    assert!(seen >= 2, "{seen}");

    let second = Session::new(beta, root.path(), &fetch)
        .load("plumb", &query, false)
        .expect("beta");
    assert_eq!(second.files.get("unit/mark.sx").expect("b"), b"beta\n");
    assert_ne!(second.digest, first.digest);
    assert!(right.load(Ordering::Relaxed) >= 2);

    let refreshed = Session::new(beta, root.path(), &fetch)
        .load("plumb", &query, true)
        .expect("refresh beta");
    assert_eq!(refreshed.digest, second.digest);
    assert_eq!(refreshed.files.get("unit/mark.sx").expect("b"), b"beta\n");

    let cached = Session::new(alpha, root.path(), &fetch)
        .load("plumb", &query, false)
        .expect("cached alpha");
    assert_eq!(cached.digest, first.digest);
    assert_eq!(left.load(Ordering::Relaxed), seen);

    let refused = Session::new("http://127.0.0.1:9", root.path(), &fetch)
        .load("plumb", &query, false)
        .expect_err("loopback http refused");
    assert!(refused.contains("normalized origin"), "{refused}");
}
