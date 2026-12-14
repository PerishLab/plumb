mod archive;
mod authority;
#[cfg(feature = "depot")]
mod bucket;
mod multi;
mod rollover;
mod scope;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::session::{Bound, Query, Session};
use super::{Baseline, Claim, Next, Seal, pack};

const ORIGIN: &str = "https://specs.plumb.perish.uk";

fn files(text: &str) -> BTreeMap<String, Vec<u8>> {
    let mut held = BTreeMap::new();
    held.insert("unit/mark.sx".into(), text.as_bytes().to_vec());
    held
}

fn placed(map: &mut BTreeMap<String, Vec<u8>>, origin: &str, key: &str, body: Vec<u8>) {
    map.insert(format!("{origin}/{key}"), body);
}

fn plant(map: &mut BTreeMap<String, Vec<u8>>, key: &str, body: Vec<u8>) {
    placed(map, ORIGIN, key, body);
}

#[test]
fn cached() {
    let base = pack(&files("one\n")).expect("base");
    let claim = Claim {
        ns: "plumb",
        generation: &base.digest,
        bundle: &base,
    };
    let seal = Seal::baseline(&claim, "v1.0.0", None, None)
        .expect("seal")
        .encode()
        .expect("encode");
    let mut map = BTreeMap::new();
    plant(
        &mut map,
        &format!("v1/objects/{}", base.digest),
        base.bytes.clone(),
    );
    plant(&mut map, "v1/plumb/baselines/v1.0.0.json", seal);
    let calls = AtomicUsize::new(0);
    let fetch = |url: &str| {
        calls.fetch_add(1, Ordering::Relaxed);
        Ok(map.get(url).cloned())
    };
    let root = tempfile::tempdir().expect("cache");
    let query = Query {
        version: "v1.0.0".into(),
        issues: Vec::new(),
    };
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let first = session.load("plumb", &query, false).expect("pull");
    let seen = calls.load(Ordering::Relaxed);
    assert!(seen >= 2, "{seen}");
    let second = session.load("plumb", &query, false).expect("cache");
    assert_eq!(calls.load(Ordering::Relaxed), seen);
    assert_eq!(first.digest, second.digest);
    assert_eq!(first.files.get("unit/mark.sx").expect("file"), b"one\n");
    let bad = root
        .path()
        .join("blob")
        .join(format!("v1/objects/{}", base.digest));
    std::fs::write(&bad, b"short").expect("corrupt");
    let error = session.load("plumb", &query, false).unwrap_err();
    assert!(error.contains("digest"), "{error}");
}

#[test]
fn folded() {
    let base = files("one\n");
    let mut extra = files("one\n");
    extra.insert("unit/next.sx".into(), b"next\n".to_vec());
    let packed = pack(&base).expect("pack");
    let claim = Claim {
        ns: "plumb",
        generation: &packed.digest,
        bundle: &packed,
    };
    let seal = Seal::baseline(&claim, "v1.0.0", None, None)
        .expect("seal")
        .encode()
        .expect("encode");
    let overlay = pack(&extra).expect("overlay");
    let generation = "a".repeat(64);
    let probe = Claim {
        ns: "plumb",
        generation: &generation,
        bundle: &overlay,
    };
    let issue = Seal::issue(&probe, 7)
        .expect("issue")
        .encode()
        .expect("encode");
    let mut merged = Seal::parse(&issue).expect("parse");
    merged.kind = "overlay".into();
    merged.sequence = Some(1);
    merged.version = Some("v1.0.0".into());
    let merged = merged.encode().expect("overlay");
    let mut map = BTreeMap::new();
    plant(
        &mut map,
        &format!("v1/objects/{}", packed.digest),
        packed.bytes,
    );
    plant(&mut map, "v1/plumb/baselines/v1.0.0.json", seal);
    plant(
        &mut map,
        &format!("v1/objects/{}", overlay.digest),
        overlay.bytes,
    );
    plant(&mut map, "v1/plumb/overlays/v1.0.0/1.json", merged);
    plant(
        &mut map,
        &format!("v1/plumb/issues/7/{generation}.json"),
        issue,
    );
    let calls = AtomicUsize::new(0);
    let fetch = |url: &str| {
        calls.fetch_add(1, Ordering::Relaxed);
        Ok(map.get(url).cloned())
    };
    let root = tempfile::tempdir().expect("cache");
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let held = session
        .material("plumb", "v1.0.0", false)
        .expect("material");
    let origin = Baseline {
        version: held.version.clone(),
        files: held.files.clone(),
    };
    let forward = Next {
        version: "v1.0.1",
        audit: None,
        retire: &[],
    };
    let snapshot = origin.fold(&held.overlays, &forward).expect("fold");
    assert_eq!(snapshot.files.get("unit/next.sx").expect("next"), b"next\n");
    let repeat = origin.fold(&held.overlays, &forward).expect("repeat");
    assert_eq!(snapshot.bundle.digest, repeat.bundle.digest);
    let skipped = Next {
        version: "v1.1.0",
        audit: None,
        retire: &[],
    };
    assert!(origin.fold(&held.overlays, &skipped).is_err());
    let retired = vec!["unit/mark.sx".to_string()];
    let rolled = Next {
        version: "v1.1.0",
        audit: Some("contract"),
        retire: &retired,
    };
    let minor = origin.fold(&held.overlays, &rolled).expect("rollover");
    assert!(!minor.files.contains_key("unit/mark.sx"));
    let query = Query {
        version: "v1.0.0".into(),
        issues: vec![Bound {
            number: 7,
            generation,
        }],
    };
    let world = session.load("plumb", &query, true).expect("issue");
    assert_eq!(world.files.get("unit/next.sx").expect("probe"), b"next\n");
    let seen = calls.load(Ordering::Relaxed);
    let again = session.load("plumb", &query, false).expect("hit");
    assert_eq!(again.digest, world.digest);
    assert_eq!(calls.load(Ordering::Relaxed), seen);
}

#[test]
fn short() {
    let base = pack(&files("one\n")).expect("base");
    let claim = Claim {
        ns: "plumb",
        generation: &base.digest,
        bundle: &base,
    };
    let mut seal = Seal::baseline(&claim, "v1.0.0", None, None).expect("seal");
    seal.size += 1;
    let encoded = seal.encode().expect("encode");
    let mut map = BTreeMap::new();
    plant(&mut map, &format!("v1/objects/{}", base.digest), base.bytes);
    plant(&mut map, "v1/plumb/baselines/v1.0.0.json", encoded);
    let fetch = |url: &str| Ok(map.get(url).cloned());
    let root = tempfile::tempdir().expect("cache");
    let query = Query {
        version: "v1.0.0".into(),
        issues: Vec::new(),
    };
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let error = session.load("plumb", &query, false).unwrap_err();
    assert!(error.contains("truncated"), "{error}");
}

#[cfg(feature = "depot")]
#[test]
fn gap() {
    let (address, worker) = bucket::spawn();
    let origin = format!("http://{address}");
    let control =
        crate::seat::bucket::Control::new("access".into(), "secret".into(), "specs".into(), origin)
            .expect("control");
    let writer = super::Writer::new(&control);
    let lodged = writer
        .lodge("plumb", 7, &files("one\n"), None)
        .expect("lodge");
    let gapped = super::Binding {
        number: 7,
        generation: &lodged.generation,
        sequence: 2,
        version: "v1.0.0",
    };
    let error = writer.merge("plumb", &gapped).expect_err("gap refused");
    assert!(error.contains("missing"), "{error}");
    let first = super::Binding {
        sequence: 1,
        ..gapped
    };
    writer.merge("plumb", &first).expect("merge 1");
    writer.merge("plumb", &gapped).expect("merge 2");
    bucket::stop(address, worker);
}

#[cfg(feature = "depot")]
#[test]
fn transport() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let url = format!(
        "http://{}/v1/plumb/baselines/v1.0.0.json",
        listener.local_addr().expect("addr")
    );
    let error = (super::session::TRANSPORT)(&url).expect_err("plaintext refused");
    assert!(error.to_ascii_lowercase().contains("https"), "{error}");
    let pending = listener.accept().expect_err("no connection");
    assert_eq!(pending.kind(), std::io::ErrorKind::WouldBlock);
}
