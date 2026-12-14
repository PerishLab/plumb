use std::collections::BTreeMap;

use super::super::archive::{empty, pack};
use super::super::seal::{Claim, History, Seal};
use super::super::session::{Bound, Query, Session};
use super::{ORIGIN, plant};

pub(super) fn base() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("unit/alpha.sx".into(), b"alpha\n".to_vec()),
        ("unit/beta.sx".into(), b"beta\n".to_vec()),
        ("unit/gamma.sx".into(), b"gamma\n".to_vec()),
    ])
}

pub(super) fn seed(map: &mut BTreeMap<String, Vec<u8>>, files: &BTreeMap<String, Vec<u8>>) {
    let packed = pack(files).expect("pack");
    let claim = Claim {
        ns: "plumb",
        generation: &packed.digest,
        bundle: &packed,
    };
    let seal = Seal::baseline(&claim, "v1.0.0", None, None)
        .expect("seal")
        .encode()
        .expect("encode");
    plant(map, &format!("v1/objects/{}", packed.digest), packed.bytes);
    plant(map, "v1/plumb/baselines/v1.0.0.json", seal);
}

pub(super) struct Draft<'a> {
    pub(super) number: u64,
    pub(super) generation: &'a str,
    pub(super) files: &'a BTreeMap<String, Vec<u8>>,
    pub(super) retire: &'a [String],
}

pub(super) fn lodge(map: &mut BTreeMap<String, Vec<u8>>, draft: &Draft<'_>) {
    let bundle = if draft.files.is_empty() {
        empty()
    } else {
        pack(draft.files).expect("pack")
    };
    let claim = Claim {
        ns: "plumb",
        generation: draft.generation,
        bundle: &bundle,
    };
    let seal = Seal::retired(&claim, draft.number, draft.retire)
        .expect("issue")
        .encode()
        .expect("encode");
    plant(map, &format!("v1/objects/{}", bundle.digest), bundle.bytes);
    plant(
        map,
        &format!("v1/plumb/issues/{}/{}.json", draft.number, draft.generation),
        seal,
    );
}

#[test]
fn seals() {
    let blank = empty();
    let generation = "a".repeat(64);
    let claim = Claim {
        ns: "plumb",
        generation: &generation,
        bundle: &blank,
    };
    assert!(Seal::issue(&claim, 1).is_err());
    let pure = Seal::retired(&claim, 1, &["unit/old.sx".into()]).expect("pure");
    assert_eq!(Seal::parse(&pure.encode().unwrap()).unwrap(), pure);

    assert!(Seal::retired(&claim, 1, &["unit/b.sx".into(), "unit/a.sx".into()]).is_err());
    assert!(Seal::retired(&claim, 1, &["unit/a.sx".into(), "unit/a.sx".into()]).is_err());
    assert!(Seal::retired(&claim, 1, &["../escape.sx".into()]).is_err());

    let files = BTreeMap::from([("unit/a.sx".into(), b"a\n".to_vec())]);
    let packed = pack(&files).expect("pack");
    let full = Claim {
        ns: "plumb",
        generation: &generation,
        bundle: &packed,
    };
    assert!(Seal::retired(&full, 2, &["unit/a.sx".into()]).is_err());
    let mixed = Seal::retired(&full, 2, &["unit/b.sx".into()]).expect("mixed");
    assert_eq!(mixed.retire, vec!["unit/b.sx"]);

    assert!(Seal::baseline(&claim, "v1.0.0", None, None).is_err());
    let retired = vec!["unit/old.sx".to_string()];
    let bad = History {
        prior: Some("v1.0.0"),
        audit: None,
        retired: &retired,
    };
    assert!(Seal::rolled(&full, "v1.1.0", &bad).is_err());
    let good = History {
        prior: Some("v1.0.0"),
        audit: Some("contract"),
        retired: &retired,
    };
    let rolled = Seal::rolled(&full, "v1.1.0", &good).expect("rolled");
    let decoded = Seal::parse(&rolled.encode().unwrap()).unwrap();
    assert_eq!(decoded.folded.unwrap().retired, retired);
}

#[test]
fn disjoint() {
    let mut map = BTreeMap::new();
    seed(&mut map, &base());

    let g9 = "1".repeat(64);
    let g42 = "2".repeat(64);
    let g100 = "3".repeat(64);
    let alpha = BTreeMap::from([("unit/alpha.sx".into(), b"alpha-v2\n".to_vec())]);
    let delta = BTreeMap::from([("unit/delta.sx".into(), b"delta\n".to_vec())]);
    let none = BTreeMap::new();
    lodge(
        &mut map,
        &Draft {
            number: 9,
            generation: &g9,
            files: &alpha,
            retire: &[],
        },
    );
    lodge(
        &mut map,
        &Draft {
            number: 42,
            generation: &g42,
            files: &none,
            retire: &["unit/beta.sx".into()],
        },
    );
    lodge(
        &mut map,
        &Draft {
            number: 100,
            generation: &g100,
            files: &delta,
            retire: &[],
        },
    );

    let fetch = |url: &str| Ok(map.get(url).cloned());
    let root = tempfile::tempdir().expect("cache");
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let query = Query {
        version: "v1.0.0".into(),
        issues: vec![
            Bound {
                number: 100,
                generation: g100,
            },
            Bound {
                number: 9,
                generation: g9,
            },
            Bound {
                number: 42,
                generation: g42,
            },
        ],
    };
    let world = session.load("plumb", &query, false).expect("multi");
    assert_eq!(world.files.get("unit/alpha.sx").unwrap(), b"alpha-v2\n");
    assert!(!world.files.contains_key("unit/beta.sx"));
    assert_eq!(world.files.get("unit/gamma.sx").unwrap(), b"gamma\n");
    assert_eq!(world.files.get("unit/delta.sx").unwrap(), b"delta\n");

    let missing = "4".repeat(64);
    lodge(
        &mut map,
        &Draft {
            number: 11,
            generation: &missing,
            files: &none,
            retire: &["unit/nope.sx".into()],
        },
    );
    let fetch = |url: &str| Ok(map.get(url).cloned());
    let session = Session::new(ORIGIN, root.path(), &fetch);
    let error = session
        .load(
            "plumb",
            &Query {
                version: "v1.0.0".into(),
                issues: vec![Bound {
                    number: 11,
                    generation: missing,
                }],
            },
            false,
        )
        .unwrap_err();
    assert!(
        error.contains("#11") && error.contains("unit/nope.sx"),
        "{error}"
    );
}
