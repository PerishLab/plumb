use super::multi;
use super::simplex::{Guard, resolve};
use super::tree::Tree;
use crate::command::guard::world::{Binding, digest};
use plumb::specs::{Claim, Seal, pack};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

pub(super) const ORIGIN: &str = "https://specs.simplex.perish.uk";
const RELEASE: &str = "https://releases.simplex.perish.uk";
const MARK: &str = "pub fn mark(seed: i64) -> i64 {\n    seed + 42\n}\n";
const ENTRY: &str = "import parcel.mark\n\npub fn main() -> i64 {\n    mark.mark(0) - 42\n}\n";
pub(super) const PASS: &str =
    "import parcel.mark\n\npub fn main() -> i64 {\n    mark.mark(0) - 42\n}\n";
const FAIL: &str = "import parcel.mark\n\npub fn main() -> i64 {\n    mark.mark(1) - 42\n}\n";

pub(super) struct Seat<'a>(pub(super) &'a Path);

impl Seat<'_> {
    pub(super) fn write(&self, rel: &str, body: &str) {
        let path = self.0.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    pub(super) fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=Plumb",
                "-c",
                "user.email=plumb@example.invalid",
            ])
            .args(args)
            .current_dir(self.0)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn fixture(&self, manifest: &str) {
        self.write(
            "simplex.toml",
            "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\napps = [\"probe\"]\n",
        );
        self.write(
            "lemmas/parcel/simplex.toml",
            "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"parcel\"\nversion = \"0.1.0\"\nchannel = \"stable\"\n",
        );
        self.write("lemmas/parcel/mark.sx", MARK);
        self.write("apps/probe/main.sx", ENTRY);
        self.write("plumb.toml", manifest);
        self.git(&["init", "-q", "-b", "main"]);
        self.git(&["add", "."]);
    }

    fn execution(&self, home: &Path) -> Option<plumb::config::Execution> {
        let ok = Command::new("simplex").arg("--version").output();
        if !ok.is_ok_and(|out| out.status.success()) {
            return None;
        }
        let mut inputs: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
            .filter(|(key, _)| {
                let text = key.to_string_lossy();
                !text.eq_ignore_ascii_case("SIMPLEX_HOME")
                    && !text.to_ascii_uppercase().starts_with("SIMPLEX_")
            })
            .collect();
        inputs.push(("SIMPLEX_HOME".into(), home.as_os_str().to_os_string()));
        let env = crate::execution::contract("simplex")
            .unwrap()
            .capture(inputs)
            .unwrap();
        Some(plumb::config::Execution::new(env, &["simplex".into()], self.0).unwrap())
    }
}

pub(super) fn plant(
    store: &mut BTreeMap<String, Vec<u8>>,
    key: &str,
    files: &BTreeMap<String, Vec<u8>>,
    seal: &Seal,
) {
    let bundle = pack(files).unwrap();
    store.insert(
        format!("{ORIGIN}/v1/objects/{}", bundle.digest),
        bundle.bytes,
    );
    store.insert(format!("{ORIGIN}/{key}"), seal.encode().unwrap());
}

fn bundle(text: &str) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([("unit/mark.sx".to_string(), text.as_bytes().to_vec())])
}

#[test]
fn specs() {
    plumb::depot::carry(crate::catalog::carried::FILES);
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let seat = Seat(root.path());
    let base = "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\n";
    seat.fixture(base);
    let Some(mut exec) = seat.execution(home.path()) else {
        return;
    };
    let tree = Tree::read(root.path(), None).unwrap();
    let local = resolve(&tree, "tree-hash".into(), &mut exec, &|_| Ok(None)).unwrap();
    assert!(local.specs.is_none());

    let mut store = BTreeMap::new();
    store.insert(
        format!("{RELEASE}/v1/channels/stable.json"),
        br#"{"schema":1,"channel":"stable","releaseVersion":"v0.1.0"}"#.to_vec(),
    );
    let first = bundle(PASS);
    let packed = pack(&first).unwrap();
    let claim = Claim {
        ns: "simplex",
        generation: &packed.digest,
        bundle: &packed,
    };
    let seal = Seal::baseline(&claim, "v0.1.0", None, None).unwrap();
    plant(
        &mut store,
        "v1/simplex/baselines/v0.1.0.json",
        &first,
        &seal,
    );

    let declared = format!("{base}[release.specs]\n");
    seat.write("plumb.toml", &declared);
    seat.git(&["add", "plumb.toml"]);
    let tree = Tree::read(root.path(), None).unwrap();
    let bound = resolve(&tree, "tree-hash".into(), &mut exec, &|url| {
        Ok(store.get(url).cloned())
    })
    .unwrap();
    assert_ne!(bound.input, local.input);
    let files = bound.specs.as_ref().unwrap();
    assert_eq!(files.get("unit/mark.sx").unwrap(), PASS.as_bytes());
    let offline = |url: &str| panic!("warm Guard unexpectedly requested {url}");
    let warm = resolve(&tree, "tree-hash".into(), &mut exec, &offline).unwrap();
    assert_eq!(warm.input, bound.input);
    assert_eq!(warm.specs, bound.specs);
    let object = home
        .path()
        .join("cache/specs/blob/v1/objects")
        .join(&packed.digest);
    std::fs::write(&object, b"tampered archive").unwrap();
    let error = resolve(&tree, "tree-hash".into(), &mut exec, &offline).unwrap_err();
    assert!(error.contains("spec digest mismatch"), "{error}");
    std::fs::write(object, &packed.bytes).unwrap();

    let commands = vec![
        vec!["simplex".into(), "format".into(), "--check".into()],
        vec!["simplex".into(), "build".into()],
        vec!["simplex".into(), "specs".into(), ".simplex/specs".into()],
    ];
    let probes = BTreeMap::new();
    let proof = |exec: &plumb::config::Execution, input: &str| {
        let binding = Binding {
            execution: Some(exec),
            probes: &probes,
        };
        digest("guard/simplex", input, &commands, &binding)
            .unwrap()
            .proof
    };
    let initial = proof(&exec, &bound.input);

    let mut next = first.clone();
    next.insert("unit/extra.sx".into(), PASS.as_bytes().to_vec());
    let packed = pack(&next).unwrap();
    let generation = "b".repeat(64);
    let claim = Claim {
        ns: "simplex",
        generation: &generation,
        bundle: &packed,
    };
    let overlay = Seal::overlay(&claim, 7, 1, "v0.1.0").unwrap();
    plant(
        &mut store,
        "v1/simplex/overlays/v0.1.0/1.json",
        &next,
        &overlay,
    );
    let warm = resolve(&tree, "tree-hash".into(), &mut exec, &offline).unwrap();
    assert_eq!(warm.input, bound.input);
    let target = plumb::specs::declare(&declared).unwrap().unwrap();
    let cache = home.path().join("cache/specs");
    plumb::specs::Session::new(ORIGIN, &cache, &|url| Ok(store.get(url).cloned()))
        .declared(&target, &[], true)
        .unwrap();
    let overlaid = resolve(&tree, "tree-hash".into(), &mut exec, &offline).unwrap();
    assert_ne!(overlaid.input, bound.input);
    assert_ne!(proof(&exec, &overlaid.input), initial);
    assert!(
        overlaid
            .specs
            .as_ref()
            .unwrap()
            .contains_key("unit/extra.sx")
    );

    let issue = "c".repeat(64);
    let claim = Claim {
        ns: "simplex",
        generation: &issue,
        bundle: &packed,
    };
    let seal = Seal::issue(&claim, 9).unwrap();
    let key = format!("v1/simplex/issues/9/{issue}.json");
    plant(&mut store, &key, &next, &seal);
    let pinned = format!(
        "{base}[release.specs]\nversion = \"v0.1.0\"\n[release.specs.issues]\n9 = \"{issue}\"\n"
    );
    seat.write("plumb.toml", &pinned);
    seat.git(&["add", "plumb.toml"]);
    let tree = Tree::read(root.path(), None).unwrap();
    let issued = resolve(&tree, "tree-hash".into(), &mut exec, &|url| {
        Ok(store.get(url).cloned())
    })
    .unwrap();
    assert_ne!(issued.input, overlaid.input);
    assert_ne!(proof(&exec, &issued.input), proof(&exec, &overlaid.input));
    assert_eq!(
        resolve(&tree, "tree-hash".into(), &mut exec, &offline)
            .unwrap()
            .input,
        issued.input
    );
    let prior = multi::Prior {
        base,
        issue: &issue,
        input: &issued.input,
    };
    multi::check(&seat, &mut exec, &mut store, &prior);
}

#[test]
fn execute() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let seat = Seat(root.path());
    seat.fixture("[identity]\nns = \"simplex\"\n");
    let Some(exec) = seat.execution(home.path()) else {
        return;
    };
    let good = bundle(PASS);
    {
        let _guard = Guard::enter(root.path(), Some(&good)).unwrap();
        assert!(root.path().join(".simplex/specs/unit/mark.sx").is_file());
        for argv in [
            vec!["simplex".into(), "format".into(), "--check".into()],
            vec!["simplex".into(), "build".into()],
            vec!["simplex".into(), "specs".into(), ".simplex/specs".into()],
        ] {
            let out = exec.output(&argv).unwrap();
            assert!(
                out.status.success(),
                "{argv:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
    assert!(!root.path().join(".simplex").exists());

    seat.write(
        "lemmas/parcel/mark.sx",
        "pub fn mark(seed: i64) -> i64 {\n        seed + 42\n}\n",
    );
    let drift = exec
        .output(&["simplex".into(), "format".into(), "--check".into()])
        .unwrap();
    assert!(!drift.status.success());
    seat.write("lemmas/parcel/mark.sx", MARK);

    let broken = bundle(FAIL);
    {
        let _guard = Guard::enter(root.path(), Some(&broken)).unwrap();
        let out = exec
            .output(&["simplex".into(), "specs".into(), ".simplex/specs".into()])
            .unwrap();
        assert!(!out.status.success());
    }
    assert!(!root.path().join(".simplex").exists());

    let escaped = BTreeMap::from([("../escape.sx".to_string(), b"x".to_vec())]);
    assert!(Guard::enter(root.path(), Some(&escaped)).is_err());
    assert!(!root.path().join(".simplex").exists());

    seat.write(".simplex/specs/prior.sx", PASS);
    assert!(Guard::enter(root.path(), Some(&good)).is_err());
}

#[test]
fn tools() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let seat = Seat(root.path());
    seat.fixture("[identity]\nns = \"simplex\"\n[[layout.seat]]\npath = \"tools\"\n");
    let Some(mut exec) = seat.execution(home.path()) else {
        return;
    };
    let tree = Tree::read(root.path(), None).unwrap();
    assert!(
        resolve(&tree, "hash".into(), &mut exec, &|_| Ok(None))
            .unwrap_err()
            .contains("layout seat tools")
    );
    seat.write("plumb.toml", "[identity]\nns = \"simplex\"\n");
    seat.write("tools/guard.sx", ENTRY);
    seat.git(&["add", "."]);
    let tree = Tree::read(root.path(), None).unwrap();
    assert!(
        resolve(&tree, "hash".into(), &mut exec, &|_| Ok(None))
            .unwrap_err()
            .contains("forbids tools/")
    );
}
