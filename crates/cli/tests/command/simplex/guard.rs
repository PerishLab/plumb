use super::{Seat, manifest};
#[cfg(unix)]
use crate::configuration::support;
use plumb::specs::{Claim, Seal, Session, pack};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

#[cfg(unix)]
const SPEC: &str = "[identity]\nns = \"simplex\"\n\
    [[layout.seat]]\npath = \"lemmas/*\"\nanchor = [\"simplex.toml\"]\n\
    [[layout.seat]]\npath = \"apps/*\"\nanchor = [\"main.sx\"]\n\
    [[layout.file]]\nname = [\"simplex.toml\"]\n\
    [release]\nauthority = \"https://releases.simplex.perish.uk\"\n\
    binaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\n";

#[cfg(unix)]
const MARK: &str = "pub fn mark(seed: i64) -> i64 {\n    seed + 42\n}\n";
#[cfg(unix)]
const ENTRY: &str = "import parcel.mark\n\npub fn main() -> i64 {\n    mark.mark(0) - 42\n}\n";
#[cfg(unix)]
const WORKSPACE: &str =
    "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\napps = [\"probe\"]\n";
#[cfg(unix)]
const DEP: &str = "\n[dependencies]\ncore = { scope = \"perish\", name = \"core\", version = \"0.1.0\", channel = \"stable\" }\n";

#[cfg(unix)]
fn publish(store: &Path) {
    let dep = tempfile::tempdir().unwrap();
    let seat = Seat(dep.path());
    seat.write(
        "simplex.toml",
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"core\"]\n",
    );
    seat.write(
        "lemmas/core/simplex.toml",
        &manifest("").replace("parcel", "core"),
    );
    seat.write(
        "lemmas/core/mark.sx",
        "pub fn mark(seed: i64) -> i64 {\n    seed + 1\n}\n",
    );
    let out = Command::new("simplex")
        .args(["publish", "lemmas/core", "--home", store.to_str().unwrap()])
        .current_dir(dep.path())
        .output()
        .unwrap();
    assert!(out.status.success());
}

#[cfg(unix)]
fn specs(seat: &Seat<'_>, store: &Path) -> std::path::PathBuf {
    const ORIGIN: &str = "https://specs.simplex.invalid.test";
    let manifest = format!("{SPEC}[release.specs]\nsource = '{ORIGIN}'\nversion = 'v0.1.0'\n");
    seat.write("plumb.toml", &manifest);
    seat.git(&["add", "plumb.toml"]);
    let target = plumb::specs::declare(&manifest).unwrap().unwrap();
    let bundle = pack(&BTreeMap::from([(
        "unit/probe.sx".into(),
        ENTRY.as_bytes().to_vec(),
    )]))
    .unwrap();
    let claim = Claim {
        ns: "simplex",
        generation: &bundle.digest,
        bundle: &bundle,
    };
    let seal = Seal::baseline(&claim, "v0.1.0", None, None)
        .unwrap()
        .encode()
        .unwrap();
    let object = format!("{ORIGIN}/v1/objects/{}", bundle.digest);
    let fetch = |url: &str| {
        Ok(match url {
            "https://specs.simplex.invalid.test/v1/simplex/baselines/v0.1.0.json" => {
                Some(seal.clone())
            }
            _ if url == object => Some(bundle.bytes.clone()),
            _ => None,
        })
    };
    let cache = store.join("cache/specs");
    Session::new(ORIGIN, &cache, &fetch)
        .declared(&target, &[], false)
        .unwrap();
    cache.join("blob/v1/objects").join(&bundle.digest)
}

#[cfg(unix)]
#[test]
fn guard() {
    let ok = Command::new("simplex").arg("--version").output();
    if !ok.is_ok_and(|o| o.status.success()) {
        return;
    }
    let fixture = tempfile::tempdir().unwrap();
    let seat = Seat(fixture.path());
    let home = tempfile::tempdir().unwrap();
    let tools = home.path().join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    support::executable(&tools.join("ectropy"), "#!/bin/sh\necho clean\n");
    for (rel, body) in [
        ("simplex.toml", WORKSPACE),
        ("lemmas/parcel/mark.sx", MARK),
        ("apps/probe/main.sx", ENTRY),
        ("plumb.toml", SPEC),
        ("AGENTS.md", support::CHARTER),
        ("LICENSE", "MIT\n"),
        (".gitignore", ""),
    ] {
        seat.write(rel, body);
    }
    seat.write("lemmas/parcel/simplex.toml", &manifest(""));
    seat.git(&["init", "-q", "-b", "feature/simplex"]);
    seat.git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/PerishLab/simplex.git",
    ]);
    support::hooks(seat.0);
    support::widths(home.path());
    seat.git(&["add", "."]);
    let root = seat.0.to_str().unwrap();
    assert!(
        seat.run(home.path(), &["affirm", root, "--write"], None)
            .status
            .success()
    );
    seat.git(&["add", "."]);
    let ok = seat.run(home.path(), &["guard", "--json"], None);
    let err = String::from_utf8_lossy(&ok.stderr);
    assert!(ok.status.success(), "{err}");
    let proof: Value = serde_json::from_slice(&ok.stdout).unwrap();
    let names: Vec<&str> = proof["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect();
    assert!(
        names.contains(&"guard/simplex") && names.contains(&"guard/plumb"),
        "{names:?}"
    );
    for bad in [
        "pub fn mark(seed: i64) -> i64 {\n        seed + 42\n}\n",
        "pub fn mark(seed: i64) -> i64 { ... }\n",
    ] {
        seat.write("lemmas/parcel/mark.sx", bad);
        seat.git(&["add", "lemmas/parcel/mark.sx"]);
        assert!(!seat.run(home.path(), &["guard"], None).status.success());
    }
    seat.write("lemmas/parcel/mark.sx", MARK);
    let store = home.path().join("simplex");
    std::fs::create_dir_all(&store).unwrap();
    publish(&store);
    seat.write("lemmas/parcel/simplex.toml", &manifest(DEP));
    seat.git(&["add", "."]);
    let tar = store.join("store/perish/core/0.1.0/stable/source.tar");
    let saved = std::fs::read(&tar).unwrap();
    std::fs::write(&tar, b"tampered").unwrap();
    let bad = seat.run(home.path(), &["guard"], Some(&store));
    assert!(
        !bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("digest mismatch")
    );
    std::fs::write(&tar, saved).unwrap();
    let object = specs(&seat, &store);
    let good = seat.run(home.path(), &["guard", "--json"], Some(&store));
    let error = String::from_utf8_lossy(&good.stderr);
    assert!(good.status.success(), "{error}");
    std::fs::write(object, b"tampered specs").unwrap();
    let bad = seat.run(home.path(), &["guard", "--json"], Some(&store));
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("spec digest mismatch"));
}

#[path = "control.rs"]
mod control;
