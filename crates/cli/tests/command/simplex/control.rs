#[path = "../../guard/protection/wharf.rs"]
mod wharf;

use super::{ENTRY, MARK, Seat, WORKSPACE, manifest, support};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use wharf::Wharf;

struct Fixture {
    root: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let seat = Seat(root.path());
        seat.write("plumb.toml", "[identity]\nns='simplex'\n[workflow.hash.guard]\nsimplex=['suite://simplex']\nectropy=['apps']\n");
        seat.write("simplex.toml", WORKSPACE);
        seat.write("lemmas/parcel/simplex.toml", &manifest(""));
        seat.write("lemmas/parcel/mark.sx", MARK);
        seat.write("apps/probe/main.sx", ENTRY);
        seat.git(&["init", "-q", "-b", "feature/control"]);
        seat.git(&[
            "remote",
            "add",
            "origin",
            "https://git.example.invalid/Example/simplex.git",
        ]);
        seat.git(&["add", "."]);
        seat.git(&["commit", "-qm", "fixture"]);
        Self { root }
    }

    fn run(&self, home: &Path, server: &Wharf, full: bool) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plumb"));
        let path = std::env::var_os("PATH").unwrap();
        let dirs = std::iter::once(home.join("tools")).chain(std::env::split_paths(&path));
        cmd.args(["guard", ".", "--json"])
            .current_dir(self.root.path())
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .env("PLUMB_HOME", home)
            .env("SIMPLEX_HOME", home.join("store"))
            .env("PLUMB_CONTROL_AUTHORITY", &server.base)
            .env_remove("PLUMB_GUARD_STRENGTH")
            .env_remove("PLUMB_GUARD_BOUNDARY");
        if full {
            cmd.env("PLUMB_GUARD_STRENGTH", "full")
                .env("PLUMB_GUARD_BOUNDARY", "head");
        }
        cmd.output().unwrap()
    }
}

fn home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let tools = home.path().join("tools");
    fs::create_dir(&tools).unwrap();
    support::executable(
        &tools.join("lagging"),
        "#!/bin/sh\nif [ \"$1\" = --version ]; then\n  case \"$0\" in\n    *ectropy) echo 'ectropy v0.22.0' ;;\n    *) echo 'simplex v0.4.1' ;;\n  esac\n  exit 0\nfi\ntouch \"$(dirname \"$0\")/called\"\nexit 91\n",
    );
    for name in ["simplex", "ectropy"] {
        std::os::unix::fs::symlink("lagging", tools.join(name)).unwrap();
    }
    home
}

fn serve(home: &Path, edit: impl FnMut(&str, &mut Vec<u8>) + Send + 'static) -> Wharf {
    let script = format!(
        "#!/bin/sh\necho \"$0 $*\" >> '{}/calls'\nif [ \"$1\" = --version ]; then echo 'simplex v0.5.0'; fi\n",
        home.display()
    );
    Wharf::serve(
        &[
            ("simplex", script.as_bytes()),
            (
                "ectropy",
                b"#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'ectropy v0.23.0'; exit 0; fi\necho clean\n",
            ),
        ],
        edit,
    )
}

fn success(result: Output) {
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn concurrent() {
    let home = home();
    let root = home.path();
    let old = root.join("control/simplex/v0.4.1");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("simplex"), "untouched").unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let server = serve(root, move |path, _| {
        if path == "/simplex/archive.tar.gz" {
            requests.fetch_add(1, Ordering::SeqCst);
        }
    });
    let first = Fixture::new();
    let second = Fixture::new();
    std::thread::scope(|scope| {
        let child = scope.spawn(|| first.run(root, &server, true));
        success(second.run(root, &server, false));
        success(child.join().unwrap());
    });
    success(second.run(root, &server, false));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let current = root.join("control/simplex/v0.5.0");
    let receipt: Value =
        serde_json::from_slice(&fs::read(current.join("receipt.json")).unwrap()).unwrap();
    assert_eq!(receipt["releaseVersion"], "v0.5.0");
    assert_eq!(
        receipt["binarySha256"],
        plumb::depot::sha(&fs::read(current.join("simplex")).unwrap())
    );
    let log = fs::read_to_string(root.join("calls")).unwrap();
    for args in ["--version", "format --check", "build"] {
        assert!(
            log.contains(&format!("{}/simplex {args}", current.display())),
            "{log}"
        );
    }
    assert_eq!(fs::read(old.join("simplex")).unwrap(), b"untouched");
    assert_eq!(
        fs::read_link(root.join("tools/simplex")).unwrap(),
        Path::new("lagging")
    );
    assert!(!root.join("tools/called").exists());
}

#[test]
fn integrity() {
    let home = home();
    let root = home.path();
    let fixture = Fixture::new();
    for file in ["archive.tar.gz", "seal.json"] {
        let server = serve(root, move |path, bytes| {
            if path.starts_with("/simplex/") && path.ends_with(file) {
                bytes[0] ^= 1;
            }
        });
        let result = fixture.run(root, &server, false);
        assert!(!result.status.success());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            error.contains("SHA-256") && error.contains(&format!("{}/simplex", server.base)),
            "{error}"
        );
        assert!(!root.join("control/simplex/v0.5.0").exists());
    }
    let server = serve(root, |_, _| {});
    success(fixture.run(root, &server, false));
    let current = root.join("control/simplex/v0.5.0");
    let binary = current.join("simplex");
    let bytes = fs::read(&binary).unwrap();
    fs::write(&binary, b"#!/bin/sh\nexit 0\n").unwrap();
    for _ in 0..2 {
        let result = fixture.run(root, &server, false);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("SHA-256"),
            "{result:?}"
        );
        fs::write(&binary, &bytes).unwrap();
        let path = current.join("receipt.json");
        let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        saved["archiveSha256"] = "0".repeat(64).into();
        fs::write(path, saved.to_string()).unwrap();
    }
    assert!(!root.join("tools/called").exists());
}

#[test]
fn ahead() {
    let fixture = Fixture::new();
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let tools = root.join("tools");
    fs::create_dir(&tools).unwrap();
    let script = format!(
        "#!/bin/sh\necho \"$0 $*\" >> '{}/calls'\nif [ \"$1\" = --version ]; then echo 'simplex v0.6.0'; fi\n",
        root.display()
    );
    support::executable(&tools.join("simplex"), &script);
    support::executable(
        &tools.join("ectropy"),
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'ectropy v0.24.0'; exit 0; fi\necho clean\n",
    );
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let server = serve(root, move |path, _| {
        if path == "/simplex/archive.tar.gz" {
            requests.fetch_add(1, Ordering::SeqCst);
        }
    });
    success(fixture.run(root, &server, false));
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(!root.join("control/simplex").exists());
    let log = fs::read_to_string(root.join("calls")).unwrap();
    for args in ["format --check", "build"] {
        assert!(
            log.contains(&format!("{}/simplex {args}", tools.display())),
            "{log}"
        );
    }

    let below = self::home();
    let server = serve(below.path(), |path, bytes| {
        if path == "/simplex/v1/channels/stable.json" {
            let mut pointer: Value = serde_json::from_slice(bytes).unwrap();
            pointer["releaseVersion"] = "v0.4.2".into();
            *bytes = serde_json::to_vec(&pointer).unwrap();
        }
    });
    let result = fixture.run(below.path(), &server, false);
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(error.contains("below minimum v0.5.0"), "{error}");
}

#[test]
fn rollover() {
    let home = home();
    let fixture = Fixture::new();
    for (tool, next, full) in [
        ("simplex", "v0.6.0", true),
        ("ectropy", "v0.24.0", false),
        ("plumb", "v0.5.1", true),
    ] {
        let mut seen = false;
        let server = serve(home.path(), move |path, bytes| {
            if path != format!("/{tool}/v1/channels/stable.json") {
                return;
            }
            if seen {
                let mut pointer: Value = serde_json::from_slice(bytes).unwrap();
                pointer["releaseVersion"] = next.into();
                *bytes = serde_json::to_vec(&pointer).unwrap();
            }
            seen = true;
        });
        let result = fixture.run(home.path(), &server, full);
        if tool != "plumb" {
            success(result);
            continue;
        }
        assert!(!result.status.success());
        let refusal: Value =
            serde_json::from_slice(&result.stdout).unwrap_or_else(|_| panic!("{result:?}"));
        assert_eq!(refusal["code"], "guard.control.rollover", "{result:?}");
        assert!(
            refusal["message"]
                .as_str()
                .unwrap()
                .contains("plumb v0.5.0 -> v0.5.1")
        );
    }
}
