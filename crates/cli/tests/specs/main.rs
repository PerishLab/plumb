mod binding;
mod cache;
mod host;
mod lifecycle;
mod matrix;
mod overlay;

use host::Server;
use plumb::specs::{Baseline, Bound, Next, Query, Session, Writer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::Ordering;

const ORIGIN: &str = "https://specs.plumb.perish.uk";

struct Home<'a>(&'a Path);

impl Home<'_> {
    fn cache(&self) -> PathBuf {
        self.0.join("cache").join("specs")
    }

    fn anonymous(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_plumb"))
            .args(args)
            .env("SIMPLEX_HOME", self.0)
            .env("PLUMB_HOME", self.0)
            .env_remove("PLUMB_SPECS_ACCESS_KEY_ID")
            .env_remove("PLUMB_SPECS_SECRET_ACCESS_KEY")
            .env_remove("PLUMB_SPECS_SECRET_ACCESS_KEY_FILE")
            .env_remove("PLUMB_SPECS_BUCKET")
            .env_remove("PLUMB_SPECS_ENDPOINT")
            .output()
            .expect("plumb")
    }

    fn raw(&self, endpoint: &str, args: &[&str]) -> Output {
        self.command(endpoint, args)
            .env("PLUMB_SPECS_BUCKET", "specs")
            .output()
            .expect("plumb")
    }

    fn command(&self, endpoint: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_plumb"));
        command
            .args(args)
            .env("SIMPLEX_HOME", self.0)
            .env("PLUMB_HOME", self.0)
            .env("PLUMB_SPECS_ACCESS_KEY_ID", "access")
            .env("PLUMB_SPECS_SECRET_ACCESS_KEY", "secret")
            .env_remove("PLUMB_SPECS_BUCKET")
            .env("PLUMB_SPECS_ENDPOINT", endpoint);
        command
    }

    fn invoke(&self, endpoint: &str, args: &[&str]) -> String {
        let output = self.raw(endpoint, args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn read(&self, args: &[&str]) -> String {
        let output = self.anonymous(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

fn manifest(root: &Path, origin: &str) {
    let text = format!(
        "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.perish.uk\"\n[release.specs]\nsource = \"{origin}\"\n"
    );
    std::fs::write(root.join("plumb.toml"), text).expect("manifest");
}

fn source(text: &str) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    files.insert("unit/mark.sx".into(), text.as_bytes().to_vec());
    files
}

fn query(version: &str, issues: Vec<Bound>) -> Query {
    Query {
        version: version.into(),
        issues,
    }
}

#[test]
fn protocol() {
    let server = Server::open();
    let control = server.control();
    let writer = Writer::new(&control);
    let files = source("one\n");
    let published = server.publish("v1.0.0", &files);
    let mut probe = files.clone();
    probe.insert("unit/next.sx".into(), b"next\n".to_vec());
    let lodged = writer.lodge("plumb", 7, &probe, None).expect("lodge");
    writer.lodge("plumb", 7, &probe, None).expect("replay");
    let mut other = probe.clone();
    other.insert("unit/next.sx".into(), b"other\n".to_vec());
    let conflict = writer.lodge("plumb", 7, &other, Some(&lodged.generation));
    assert!(conflict.expect_err("conflict").contains("conflicts"));
    assert!(server.mark.load(Ordering::Relaxed));
    let binding = plumb::specs::Binding {
        number: 7,
        generation: &lodged.generation,
        sequence: 1,
        version: "v1.0.0",
    };
    writer.merge("plumb", &binding).expect("merge");

    let dir = tempfile::tempdir().expect("home");
    let home = Home(dir.path());
    let cache = home.cache();
    let root = tempfile::tempdir().expect("root");
    manifest(root.path(), ORIGIN);
    let fetch = |url: &str| server.routed(ORIGIN, url);
    let session = Session::new(ORIGIN, &cache, &fetch);
    let standing = query("v1.0.0", Vec::new());
    let world = session.load("plumb", &standing, false).expect("pull");
    assert_eq!(world.files.get("unit/next.sx").expect("next"), b"next\n");
    let seen = server.gets.load(Ordering::Relaxed);
    assert!(seen >= 3, "{seen}");
    let again = session.load("plumb", &standing, false).expect("cache");
    assert_eq!(again.digest, world.digest);
    assert_eq!(server.gets.load(Ordering::Relaxed), seen);
    let bound = query(
        "v1.0.0",
        vec![Bound {
            number: 7,
            generation: lodged.generation.clone(),
        }],
    );
    let issued = session.load("plumb", &bound, false).expect("issue");
    assert_eq!(issued.files.get("unit/next.sx").expect("probe"), b"next\n");
    let seen = server.gets.load(Ordering::Relaxed);
    let repeated = session.load("plumb", &bound, false).expect("issue cache");
    assert_eq!(repeated.digest, issued.digest);
    assert_eq!(server.gets.load(Ordering::Relaxed), seen);

    let seat = root.path().to_str().unwrap();
    assert_eq!(home.read(&["specs", "authority", seat]).trim(), ORIGIN);
    let pulled = home.read(&["specs", "pull", seat, "--version", "v1.0.0", "--json"]);
    assert!(pulled.contains(&world.digest));
    assert_eq!(server.gets.load(Ordering::Relaxed), seen);

    let units = tempfile::tempdir().expect("units");
    let nested = units.path().join("unit").join("sub");
    std::fs::create_dir_all(&nested).expect("nested");
    std::fs::write(nested.join("extra.sx"), b"extra\n").expect("extra");
    let gen8 = "b".repeat(64);
    let folder = units.path().to_str().unwrap();
    let lodged = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "8",
            "--dir",
            folder,
            "--generation",
            &gen8,
        ],
    );
    assert_eq!(lodged.trim(), format!("v1/plumb/issues/8/{gen8}.json"));
    let target = query(
        "v1.0.0",
        vec![Bound {
            number: 8,
            generation: gen8.clone(),
        }],
    );
    session.load("plumb", &target, false).expect("hydrate");
    let issue = home.read(&[
        "specs",
        "pull",
        seat,
        "--version",
        "v1.0.0",
        "--issue",
        "8",
        "--generation",
        &gen8,
        "--json",
    ]);
    assert!(issue.contains("unit/sub/extra.sx"));
    let gapped = home.raw(
        &server.endpoint,
        &[
            "specs",
            "merge",
            seat,
            "--issue",
            "8",
            "--generation",
            &gen8,
            "--sequence",
            "3",
            "--version",
            "v1.0.0",
        ],
    );
    assert!(!gapped.status.success());
    let merged = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "merge",
            seat,
            "--issue",
            "8",
            "--generation",
            &gen8,
            "--sequence",
            "2",
            "--version",
            "v1.0.0",
        ],
    );
    assert_eq!(merged.trim(), "v1/plumb/overlays/v1.0.0/2.json");

    let material = session.material("plumb", "v1.0.0", true).expect("material");
    let origin = Baseline {
        version: material.version,
        files: material.files,
    };
    let forward = Next {
        version: "v1.0.1",
        audit: None,
        retire: &[],
    };
    let snapshot = origin.fold(&material.overlays, &forward).expect("fold");
    writer
        .publish("plumb", "v1.0.0", &snapshot, None)
        .expect("publish next");
    session
        .load("plumb", &query("v1.0.1", Vec::new()), false)
        .expect("hydrate");
    let next = home.read(&["specs", "pull", seat, "--version", "v1.0.1", "--json"]);
    assert!(next.contains("unit/sub/extra.sx"));
    let fresh = tempfile::tempdir().expect("fresh");
    server.mutate(&format!("v1/objects/{published}"));
    let broken = Session::new(ORIGIN, fresh.path(), &fetch);
    let error = broken.load("plumb", &standing, true).expect_err("mismatch");
    assert!(error.contains("digest"), "{error}");
    server.stop();
}

#[test]
fn plaintext() {
    let server = Server::open();
    server.publish("v1.0.0", &source("plain\n"));
    let dir = tempfile::tempdir().expect("home");
    let home = Home(dir.path());
    let root = tempfile::tempdir().expect("root");
    manifest(root.path(), &server.endpoint);
    let seat = root.path().to_str().unwrap();

    assert!(
        !home
            .anonymous(&["specs", "authority", seat])
            .status
            .success()
    );
    let pull = home.anonymous(&["specs", "pull", seat, "--version", "v1.0.0", "--json"]);
    assert!(!pull.status.success());
    assert_eq!(server.gets.load(Ordering::Relaxed), 0);
    let fold = home.anonymous(&[
        "specs", "fold", seat, "--from", "v1.0.0", "--to", "v1.0.1", "--json",
    ]);
    assert!(!fold.status.success());
    assert_eq!(server.gets.load(Ordering::Relaxed), 0);
    let standing = query("v1.0.0", Vec::new());
    assert!(plumb::specs::pull(&server.endpoint, "plumb", &standing, false).is_err());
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
