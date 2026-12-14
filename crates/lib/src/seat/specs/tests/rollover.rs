use std::collections::BTreeMap;

use super::super::fold::{Baseline, Generation, Next, Slot};
use super::super::session::{Bound, Query, Session};
use super::ORIGIN;
use super::multi::{Draft, base, lodge, seed};

struct Case {
    name: &'static str,
    left: BTreeMap<String, Vec<u8>>,
    drop: Vec<String>,
    right: BTreeMap<String, Vec<u8>>,
    gone: Vec<String>,
    path: &'static str,
}

#[test]
fn conflicts() {
    let cases = vec![
        Case {
            name: "modify+modify",
            left: BTreeMap::from([("unit/alpha.sx".into(), b"a1\n".to_vec())]),
            drop: vec![],
            right: BTreeMap::from([("unit/alpha.sx".into(), b"a2\n".to_vec())]),
            gone: vec![],
            path: "unit/alpha.sx",
        },
        Case {
            name: "add+add",
            left: BTreeMap::from([("unit/new.sx".into(), b"n1\n".to_vec())]),
            drop: vec![],
            right: BTreeMap::from([("unit/new.sx".into(), b"n2\n".to_vec())]),
            gone: vec![],
            path: "unit/new.sx",
        },
        Case {
            name: "modify+retire",
            left: BTreeMap::from([("unit/beta.sx".into(), b"b1\n".to_vec())]),
            drop: vec![],
            right: BTreeMap::new(),
            gone: vec!["unit/beta.sx".into()],
            path: "unit/beta.sx",
        },
        Case {
            name: "retire+retire",
            left: BTreeMap::new(),
            drop: vec!["unit/gamma.sx".into()],
            right: BTreeMap::new(),
            gone: vec!["unit/gamma.sx".into()],
            path: "unit/gamma.sx",
        },
    ];

    for case in cases {
        let mut map = BTreeMap::new();
        seed(&mut map, &base());
        let first = "a".repeat(64);
        let second = "b".repeat(64);
        lodge(
            &mut map,
            &Draft {
                number: 9,
                generation: &first,
                files: &case.left,
                retire: &case.drop,
            },
        );
        lodge(
            &mut map,
            &Draft {
                number: 20,
                generation: &second,
                files: &case.right,
                retire: &case.gone,
            },
        );
        let fetch = |url: &str| Ok(map.get(url).cloned());
        let root = tempfile::tempdir().expect("cache");
        let session = Session::new(ORIGIN, root.path(), &fetch);
        let error = session
            .load(
                "plumb",
                &Query {
                    version: "v1.0.0".into(),
                    issues: vec![
                        Bound {
                            number: 20,
                            generation: second,
                        },
                        Bound {
                            number: 9,
                            generation: first,
                        },
                    ],
                },
                false,
            )
            .unwrap_err();
        assert!(
            error.contains("#9") && error.contains("#20") && error.contains(case.path),
            "{}: {error}",
            case.name
        );

        let origin = Baseline {
            version: "v1.0.0".into(),
            files: base(),
        };
        let slots = vec![
            Slot {
                number: 9,
                files: case.left,
                retire: case.drop,
            },
            Slot {
                number: 20,
                files: case.right,
                retire: case.gone,
            },
        ];
        let refused = origin
            .combine(
                &[],
                &slots,
                &Next {
                    version: "v1.1.0",
                    audit: Some("audit"),
                    retire: &[],
                },
            )
            .unwrap_err();
        assert!(
            refused.contains("#9") && refused.contains("#20") && refused.contains(case.path),
            "{} fold: {refused}",
            case.name
        );
    }
}

#[test]
fn steps() {
    let origin = Baseline {
        version: "v1.2.3".into(),
        files: base(),
    };
    let tombstone = vec![Slot {
        number: 9,
        files: BTreeMap::from([("unit/delta.sx".into(), b"delta\n".to_vec())]),
        retire: vec!["unit/beta.sx".into()],
    }];

    for next in [
        Next {
            version: "v1.2.4",
            audit: None,
            retire: &[],
        },
        Next {
            version: "v1.3.0",
            audit: None,
            retire: &[],
        },
        Next {
            version: "v2.0.0",
            audit: None,
            retire: &[],
        },
    ] {
        assert!(origin.combine(&[], &tombstone, &next).is_err());
    }

    let minor = origin
        .combine(
            &[Generation::default()],
            &tombstone,
            &Next {
                version: "v1.3.0",
                audit: Some("minor retire"),
                retire: &[],
            },
        )
        .expect("minor");
    assert_eq!(minor.retired, vec!["unit/beta.sx"]);
    assert!(!minor.files.contains_key("unit/beta.sx"));
    assert!(minor.files.contains_key("unit/delta.sx"));

    let major = origin
        .combine(
            &[],
            &tombstone,
            &Next {
                version: "v2.0.0",
                audit: Some("major retire"),
                retire: &["unit/gamma.sx".into()],
            },
        )
        .expect("major");
    assert_eq!(major.retired, vec!["unit/beta.sx", "unit/gamma.sx"]);
    assert!(!major.files.contains_key("unit/beta.sx"));
    assert!(!major.files.contains_key("unit/gamma.sx"));
    assert!(major.files.contains_key("unit/alpha.sx"));
    assert!(major.files.contains_key("unit/delta.sx"));
}
