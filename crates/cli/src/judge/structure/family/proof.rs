use super::*;

#[test]
fn merged() {
    let mut found = BTreeMap::from([("cargo".into(), 2), ("npm".into(), 1)]);
    merge(
        &mut found,
        BTreeMap::from([("cargo".into(), 14), ("npm".into(), 1)]),
    );
    merge(&mut found, BTreeMap::from([("npm".into(), 4)]));
    assert_eq!(found.get("cargo").copied(), Some(14));
    assert_eq!(found.get("npm").copied(), Some(4));
}

#[test]
fn parsing() {
    let body = br#"{
        "marker":"v0.19.1",
        "commit":"dbfa7ab4f1bce015033b9afe33ae5b9f93ffe512",
        "state":"complete",
        "repository":"PerishLab/radicula",
        "media":{"cargo":"published","npm":"published","binaries":"none"}
    }"#;
    let held = parsed(body, "v0.19.1", "memory").expect("record");
    assert_eq!(held.state, "complete");
    assert_eq!(held.repository, "PerishLab/radicula");
    assert_eq!(
        held.media.get("cargo").map(String::as_str),
        Some("published")
    );
}

#[test]
fn counted() {
    let record = Record {
        state: "complete".into(),
        repository: "PerishLab/radicula".into(),
        commit: "deadbeef".into(),
        media: BTreeMap::from([
            ("cargo".into(), "published".into()),
            ("npm".into(), "published".into()),
            ("binaries".into(), "published".into()),
        ]),
    };
    let held = sections(
        "[release.cargo]\npackages = [\"a\", \"b\", \"c\"]\n[release.npm]\npackages = [\"x\"]\n",
    )
    .unwrap();
    assert_eq!(held.get("cargo").copied(), Some(3));
    assert_eq!(held.get("npm").copied(), Some(1));
    let packed: BTreeMap<_, _> = record
        .media
        .iter()
        .filter(|(name, state)| packaged(name) && *state == "published")
        .map(|(name, _)| (name.clone(), held.get(name).copied().unwrap_or(0)))
        .collect();
    assert_eq!(packed.get("cargo").copied(), Some(3));
    assert!(!packed.contains_key("binaries"));
}

#[test]
fn skipped() {
    let record = Record {
        state: "incomplete".into(),
        repository: "PerishLab/radicula".into(),
        commit: "deadbeef".into(),
        media: BTreeMap::from([("cargo".into(), "published".into())]),
    };
    assert!(super::counted(&record).unwrap().is_empty());
}

#[test]
fn latest() {
    let listing = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\trefs/tags/v0.18.0
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\trefs/tags/v0.19.1^{}
cccccccccccccccccccccccccccccccccccccccc\trefs/tags/v0.19.1
dddddddddddddddddddddddddddddddddddddddd\trefs/tags/v0.19.1-rc.1^{}
";
    let held = plumb::land::rejoin::latest(plumb::land::rejoin::tags(listing)).unwrap();
    assert_eq!(held.marker, "v0.19.1");
    assert_eq!(held.commit, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
}

#[test]
fn trusted() {
    assert!(super::trusted("PerishLab/radicula"));
    assert!(!super::trusted("PerishLab/radicula/extra"));
    assert!(!super::trusted("https://example.com/x"));
    assert!(super::hashed("dbfa7ab"));
    assert!(!super::hashed("xyz"));
    assert!(!super::hashed("short"));
}

#[test]
fn host() {
    let held = super::host("radicula");
    assert_eq!(held.base(), "https://releases.radicula.perish.uk");
    assert_eq!(
        held.pointer("stable"),
        "https://releases.radicula.perish.uk/v1/channels/stable.json"
    );
    assert_eq!(
        held.distribution("stable", "v0.20.0"),
        "https://releases.radicula.perish.uk/v1/releases/stable/v0.20.0/distribution.json"
    );
}

#[test]
fn absent() {
    let held = super::census::census(&["crest", "design"], |_| Ok(BTreeMap::new()));
    assert!(super::census::writable(&held));
    match super::census::kept(held) {
        Widths::Known(found) => assert!(found.is_empty()),
        Widths::Blind(error) => panic!("{error}"),
    }
}

#[test]
fn isolated() {
    let held = super::census::census(&["crest", "plumb"], |name| {
        if name == "crest" {
            Err("cannot fetch public bucket object: io: unexpected end of file".into())
        } else {
            Ok(BTreeMap::from([("cargo".into(), 2), ("npm".into(), 1)]))
        }
    });
    assert!(!super::census::writable(&held));
    match super::census::kept(held) {
        Widths::Known(found) => {
            assert_eq!(found.get("cargo").copied(), Some(2));
            assert_eq!(found.get("npm").copied(), Some(1));
        }
        Widths::Blind(error) => panic!("{error}"),
    }
}

#[test]
fn unknown() {
    let held = super::census::census(&["codehull"], |_| {
        Err("cannot fetch public bucket object: io: unexpected end of file".into())
    });
    assert!(!super::census::writable(&held));
    match super::census::kept(held) {
        Widths::Blind(error) => assert!(error.contains("codehull")),
        Widths::Known(_) => panic!("expected unknown widths"),
    }
}

fn widths(value: usize) -> BTreeMap<String, usize> {
    BTreeMap::from([("cargo".into(), value)])
}

fn known(held: Widths, value: usize) {
    match held {
        Widths::Known(found) => assert_eq!(found, widths(value)),
        Widths::Blind(error) => panic!("{error}"),
    }
}

fn survey(root: &Path, collect: impl FnOnce() -> census::Census) -> Widths {
    resolve(|_| None, |tool| Some(root.join(tool)), collect)
}

#[test]
fn reuse() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("plumb/state/family-widths.json");
    known(survey(root.path(), || census::Census::Entire(widths(1))), 1);
    assert_eq!(read(&path).unwrap(), widths(1));
    known(survey(root.path(), || panic!("unexpected census")), 1);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - DAY - Duration::from_secs(10))
        .unwrap();
    known(
        survey(root.path(), || census::Census::Partial(widths(2))),
        2,
    );
    assert!(matches!(
        survey(root.path(), || census::Census::Blind("unknown".into())),
        Widths::Blind(_)
    ));
    assert_eq!(read(&path).unwrap(), widths(1));
    known(survey(root.path(), || census::Census::Entire(widths(3))), 3);
    assert_eq!(read(&path).unwrap(), widths(3));
}

#[test]
fn precedence() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("custom");
    let explicit = root.path().join("widths.json");
    let value = |key: &str| (key == "PLUMB_HOME").then(|| home.display().to_string());
    known(
        resolve(value, |_| panic!(), || census::Census::Entire(widths(1))),
        1,
    );
    assert_eq!(
        read(&home.join("state/family-widths.json")).unwrap(),
        widths(1)
    );
    let observe = || {
        resolve(
            |key| match key {
                "PLUMB_FAMILY_WIDTHS" => Some(explicit.display().to_string()),
                _ => value(key),
            },
            |_| panic!(),
            || panic!(),
        )
    };
    assert!(matches!(observe(), Widths::Blind(_)));
    Cache(explicit.clone()).store(&widths(2)).unwrap();
    known(observe(), 2);
    known(resolve(value, |_| panic!(), || panic!()), 1);
}

#[test]
fn interrupted() {
    use std::io::Write;
    let root = tempfile::tempdir().unwrap();
    let cache = Cache(root.path().join("family-widths.json"));
    cache.store(&widths(1)).unwrap();
    let result = cache.publish(|draft| {
        draft.write_all(b"{")?;
        Err(std::io::Error::other("interrupted"))
    });
    assert!(result.is_err());
    known(cache.cached().unwrap(), 1);
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[test]
fn concurrent() {
    use std::io::Write;
    let root = tempfile::tempdir().unwrap();
    let cache = Cache(root.path().join("family-widths.json"));
    cache.store(&widths(1)).unwrap();
    std::thread::scope(|scope| {
        cache
            .publish(|draft| {
                draft.write_all(b"{")?;
                scope
                    .spawn(|| {
                        known(cache.cached().unwrap(), 1);
                        cache.store(&widths(2)).unwrap();
                    })
                    .join()
                    .unwrap();
                known(cache.cached().unwrap(), 2);
                draft.write_all(br#""cargo":3}"#)
            })
            .unwrap();
    });
    known(cache.cached().unwrap(), 3);
}
