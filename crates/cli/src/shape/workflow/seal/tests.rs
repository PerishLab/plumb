use super::{Coordinate, Seal, hydrate};
use crate::shape::workflow::simplex::graph;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

const ORIGIN: &str = "https://fixture.invalid";
const SOURCE: &[u8] = b"source archive";
const API: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ABI: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn coordinate(name: &str) -> Coordinate {
    Coordinate {
        scope: "perish".into(),
        name: name.into(),
        version: "0.1.0".into(),
        channel: "stable".into(),
    }
}

fn seal(name: &str, nested: &str) -> String {
    let digest = plumb::depot::sha(SOURCE);
    format!(
        "schema = 'simplex.seal/v1'\nscope = 'perish'\nname = '{name}'\nversion = '0.1.0'\nchannel = 'stable'\nsource = '{digest}'\napi = '{API}'\nabi = '{ABI}'\n{nested}"
    )
}

fn lock(name: &str, api: &str) -> String {
    let digest = plumb::depot::sha(SOURCE);
    format!(
        "[[dependencies]]\nalias = '{name}'\nscope = 'perish'\nname = '{name}'\nversion = '0.1.0'\nchannel = 'stable'\nsource = '{digest}'\napi = '{api}'\nabi = '{ABI}'\n"
    )
}

fn parcel(home: &Path, name: &str) -> PathBuf {
    home.join("store").join(coordinate(name).display())
}

fn cached(home: &Path, name: &str, nested: &str) {
    let dir = parcel(home, name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("seal.toml"), seal(name, nested)).unwrap();
    fs::write(dir.join("source.tar"), SOURCE).unwrap();
}

#[test]
fn transitive() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    cached(home, "outer", &lock("inner", API));
    let targets = [coordinate("outer")];
    let requests = RefCell::new(Vec::new());
    hydrate(home, &targets, ORIGIN, |url| {
        requests.borrow_mut().push(url.to_string());
        match url.strip_prefix(ORIGIN).unwrap() {
            "/perish/inner/0.1.0/stable/seal.toml" => Ok(Some(seal("inner", "").into_bytes())),
            "/perish/inner/0.1.0/stable/source.tar" => Ok(Some(SOURCE.to_vec())),
            _ => panic!("unexpected request {url}"),
        }
    })
    .unwrap();
    assert_eq!(requests.into_inner().len(), 2);
    let verified = Seal::verify(home, &targets).unwrap();
    assert_eq!(verified.len(), 2);
    assert_eq!(
        fs::read(parcel(home, "inner").join("source.tar")).unwrap(),
        SOURCE
    );
    hydrate(home, &targets, ORIGIN, |url| {
        panic!("unexpected request {url}")
    })
    .unwrap();
}

#[test]
fn retry() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let dir = parcel(home, "outer");
    let targets = [coordinate("outer")];
    let error = hydrate(home, &targets, ORIGIN, |url| {
        Ok(Some(if url.ends_with("seal.toml") {
            seal("outer", "").into_bytes()
        } else {
            b"tampered".to_vec()
        }))
    })
    .unwrap_err();
    assert!(error.contains("source.tar digest mismatch"));
    assert!(!dir.join("seal.toml").exists());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("source.tar"), SOURCE).unwrap();
    hydrate(home, &targets, ORIGIN, |url| {
        Ok(Some(if url.ends_with("seal.toml") {
            seal("outer", "").into_bytes()
        } else {
            SOURCE.to_vec()
        }))
    })
    .unwrap();
    assert_eq!(Seal::verify(home, &targets).unwrap().len(), 1);
    fs::write(dir.join("source.tar"), b"tampered").unwrap();
    let error = hydrate(home, &targets, ORIGIN, |url| {
        panic!("unexpected request {url}")
    })
    .unwrap_err();
    assert!(error.contains("source.tar digest mismatch"));
}

#[test]
fn pinned() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let targets = [coordinate("outer")];
    let error = hydrate(home, &targets, ORIGIN, |url| {
        let bytes = match url.strip_prefix(ORIGIN).unwrap() {
            "/perish/outer/0.1.0/stable/seal.toml" => {
                seal("outer", &lock("inner", ABI)).into_bytes()
            }
            "/perish/inner/0.1.0/stable/seal.toml" => seal("inner", "").into_bytes(),
            _ => SOURCE.to_vec(),
        };
        Ok(Some(bytes))
    })
    .unwrap_err();
    assert!(error.contains("disagrees with its pinned seal"));
    for name in ["outer", "inner"] {
        assert!(!parcel(home, name).join("seal.toml").exists());
    }
}

#[test]
fn world() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    cached(home, "left", &lock("inner", API));
    cached(
        home,
        "right",
        &lock("inner", API).replace("0.1.0", "0.1.11"),
    );
    let mut winner = coordinate("inner");
    winner.version = "0.1.11".into();
    let dir = home.join("store").join(winner.display());
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("seal.toml"),
        seal("inner", "").replace("0.1.0", "0.1.11"),
    )
    .unwrap();
    fs::write(dir.join("source.tar"), SOURCE).unwrap();
    let roots = [coordinate("left"), coordinate("right")];
    let offline = |url: &str| panic!("warm world unexpectedly requested {url}");
    let seals = super::world(home, &roots, ORIGIN, offline).unwrap();
    assert_eq!(seals.len(), 3);
    assert_eq!(seals[0].coordinate, winner);
    assert!(!parcel(home, "inner").exists());

    for (before, after) in [
        ("0.1.0", "1.1.0"),
        ("0.1.0", "0.2.0"),
        ("'stable'", "'next'"),
    ] {
        cached(home, "left", &lock("inner", API).replace(before, after));
        let error = super::world(home, &roots, ORIGIN, offline).unwrap_err();
        assert!(
            error.contains("incompatible Simplex coordinates"),
            "{error}"
        );
    }

    cached(home, "core", "");
    cached(home, "left", &lock("core", API));
    cached(home, "right", &lock("core", API));
    cached(
        home,
        "apex",
        &format!("{}{}", lock("left", API), lock("right", API)),
    );
    let seals = super::world(home, &[coordinate("apex")], ORIGIN, offline).unwrap();
    assert_eq!(seals.len(), 4);

    let chain = ["apex", "high", "mid", "low", "base"];
    for (index, name) in chain.iter().enumerate() {
        let nested = chain
            .get(index + 1)
            .map(|next| lock(next, API))
            .unwrap_or_default();
        cached(home, name, &nested);
    }
    assert_eq!(
        super::world(home, &[coordinate("apex")], ORIGIN, offline)
            .unwrap()
            .len(),
        5
    );

    cached(home, "left", &lock("right", API));
    cached(home, "right", &lock("left", API));
    let error = super::world(home, &[coordinate("left")], ORIGIN, offline).unwrap_err();
    assert!(error.contains("cyclic Simplex dependency"), "{error}");

    let nested: String = (0..graph::NODES)
        .map(|index| lock(&format!("n{index}"), API))
        .collect();
    cached(home, "apex", &nested);
    let error = super::world(home, &[coordinate("apex")], ORIGIN, offline).unwrap_err();
    assert!(error.contains("dependency node limit 256"), "{error}");
}
