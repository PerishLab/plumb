use super::simplex::resolve;
use super::tests::{ORIGIN, PASS, Seat, plant};
use super::tree::Tree;
use plumb::specs::{Claim, Seal, empty, pack};
use std::collections::BTreeMap;

pub(super) struct Prior<'a> {
    pub(super) base: &'a str,
    pub(super) issue: &'a str,
    pub(super) input: &'a str,
}

struct Case<'a> {
    alpha: u64,
    left: BTreeMap<String, Vec<u8>>,
    drop: Vec<String>,
    beta: u64,
    right: BTreeMap<String, Vec<u8>>,
    gone: Vec<String>,
    path: &'a str,
}

struct Seed<'a> {
    number: u64,
    generation: &'a str,
    files: &'a BTreeMap<String, Vec<u8>>,
    retire: &'a [String],
}

fn seed(store: &mut BTreeMap<String, Vec<u8>>, input: &Seed<'_>) {
    let number = input.number;
    let generation = input.generation;
    if input.files.is_empty() {
        let blank = empty();
        let claim = Claim {
            ns: "simplex",
            generation,
            bundle: &blank,
        };
        let seal = Seal::retired(&claim, number, input.retire).unwrap();
        store.insert(format!("{ORIGIN}/v1/objects/{}", blank.digest), blank.bytes);
        store.insert(
            format!("{ORIGIN}/v1/simplex/issues/{number}/{generation}.json"),
            seal.encode().unwrap(),
        );
        return;
    }
    let packed = pack(input.files).unwrap();
    let claim = Claim {
        ns: "simplex",
        generation,
        bundle: &packed,
    };
    let seal = Seal::retired(&claim, number, input.retire).unwrap();
    plant(
        store,
        &format!("v1/simplex/issues/{number}/{generation}.json"),
        input.files,
        &seal,
    );
}

pub(super) fn check(
    seat: &Seat<'_>,
    exec: &mut plumb::config::Execution,
    store: &mut BTreeMap<String, Vec<u8>>,
    prior: &Prior<'_>,
) {
    let second = "d".repeat(64);
    let files = BTreeMap::from([("unit/more.sx".into(), PASS.as_bytes().to_vec())]);
    seed(
        store,
        &Seed {
            number: 12,
            generation: &second,
            files: &files,
            retire: &[],
        },
    );
    let paired = format!(
        "{}[release.specs]\nversion = \"v0.1.0\"\n[release.specs.issues]\n9 = \"{}\"\n12 = \"{second}\"\n",
        prior.base, prior.issue
    );
    seat.write("plumb.toml", &paired);
    seat.git(&["add", "plumb.toml"]);
    let tree = Tree::read(seat.0, None).unwrap();
    let multi = resolve(&tree, "tree-hash".into(), exec, &|url| {
        Ok(store.get(url).cloned())
    })
    .unwrap();
    assert_ne!(multi.input, prior.input);
    assert!(multi.specs.as_ref().unwrap().contains_key("unit/more.sx"));

    let cases = [
        Case {
            alpha: 21,
            left: BTreeMap::from([("unit/mark.sx".into(), PASS.as_bytes().to_vec())]),
            drop: vec![],
            beta: 22,
            right: BTreeMap::from([("unit/mark.sx".into(), PASS.as_bytes().to_vec())]),
            gone: vec![],
            path: "unit/mark.sx",
        },
        Case {
            alpha: 23,
            left: BTreeMap::from([("unit/clash.sx".into(), PASS.as_bytes().to_vec())]),
            drop: vec![],
            beta: 24,
            right: BTreeMap::from([("unit/clash.sx".into(), PASS.as_bytes().to_vec())]),
            gone: vec![],
            path: "unit/clash.sx",
        },
        Case {
            alpha: 25,
            left: BTreeMap::from([("unit/extra.sx".into(), PASS.as_bytes().to_vec())]),
            drop: vec![],
            beta: 26,
            right: BTreeMap::new(),
            gone: vec!["unit/extra.sx".into()],
            path: "unit/extra.sx",
        },
        Case {
            alpha: 27,
            left: BTreeMap::new(),
            drop: vec!["unit/extra.sx".into()],
            beta: 28,
            right: BTreeMap::new(),
            gone: vec!["unit/extra.sx".into()],
            path: "unit/extra.sx",
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let left = format!("{:064x}", index * 2 + 100);
        let right = format!("{:064x}", index * 2 + 101);
        seed(
            store,
            &Seed {
                number: case.alpha,
                generation: &left,
                files: &case.left,
                retire: &case.drop,
            },
        );
        seed(
            store,
            &Seed {
                number: case.beta,
                generation: &right,
                files: &case.right,
                retire: &case.gone,
            },
        );
        let manifest = format!(
            "{}[release.specs]\nversion = \"v0.1.0\"\n[release.specs.issues]\n{} = \"{left}\"\n{} = \"{right}\"\n",
            prior.base, case.alpha, case.beta
        );
        seat.write("plumb.toml", &manifest);
        seat.git(&["add", "plumb.toml"]);
        let tree = Tree::read(seat.0, None).unwrap();
        let error = resolve(&tree, "tree-hash".into(), exec, &|url| {
            Ok(store.get(url).cloned())
        })
        .unwrap_err();
        let one = format!("#{}", case.alpha);
        let two = format!("#{}", case.beta);
        assert!(
            error.contains(&one) && error.contains(&two) && error.contains(case.path),
            "{error}"
        );
    }
}
