use super::{Selection, tree::Index, world::Prepared};
use plumb::{guard::Descriptor, packages::Observation};
use std::{env, fs, path::Path, process::Command};

#[derive(serde::Deserialize, serde::Serialize)]
struct Frame {
    depot: String,
    material: String,
    proof: String,
    rust: String,
    observation: String,
}

fn prepare(root: &Path, stage: bool, hosted: bool) -> Frame {
    let tree = plumb::guard::tree(root).unwrap();
    let index = Index::new(root, &tree).unwrap();
    let seat = super::cargo::seat(root, &tree).unwrap();
    let mut prepared = Prepared::new(root, &index, Selection::Local, seat.as_deref()).unwrap();
    let checks = &prepared.checks;
    let find = |name| checks.iter().find(|c| c.proof.name == name).unwrap();
    let (plumb, rust) = (find("guard/plumb"), find("guard/rust"));
    let env = |name| &find(name).execution.as_ref().unwrap().environment;
    let (seen, law, other) = (env("guard/plumb"), env("guard/ectropy"), env("guard/rust"));
    let clear = |e: &plumb::config::Environment| {
        e.get("PLUMB_DEPOT_MARK").is_none() && e.get("PLUMB_CONFIGURATION").is_none()
    };
    let mark = Some(prepared.depot.as_str());
    assert!(if hosted {
        clear(seen) && clear(law)
    } else {
        seen.get("PLUMB_DEPOT_MARK") == mark && law.get("PLUMB_DEPOT_MARK") == mark
    });
    assert!(clear(other));
    let text = seen.get("PLUMB_PACKAGES_OBSERVATION").unwrap();
    let seen = Observation::read(&index.root, text).unwrap();
    assert_eq!(seen.resolution.tree, tree);
    let actions = checks.iter().map(|c| c.proof.clone()).collect();
    let proof = Descriptor::new(root, tree.clone(), actions).unwrap();
    let proof = proof
        .resolved(prepared.resolution.clone().unwrap())
        .unwrap();
    assert_eq!(proof.depot, prepared.depot);
    let frame = Frame {
        depot: proof.depot.clone(),
        material: prepared.material.clone(),
        proof: plumb.proof.world.clone(),
        rust: rust.proof.world.clone(),
        observation: text.to_owned(),
    };
    if stage {
        plumb::guard::stage(root, &proof).unwrap();
        assert!(prepared.reused(root, &tree).is_some());
        prepared.depot = "0".repeat(64);
    }
    assert!(prepared.reused(root, &tree).is_none());
    frame
}

fn child(home: &Path, root: &Path, mode: &str) -> Frame {
    let test = "command::guard::precommit::probe::source";
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("PLUMB_WORLD_TEST", mode)
        .env("PLUMB_WORLD_ROOT", root)
        .env("PLUMB_HOME", home)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{err}");
    serde_json::from_slice(&fs::read(home.join(format!("{mode}.json"))).unwrap()).unwrap()
}

#[test]
fn source() {
    if let Some(mode) = env::var_os("PLUMB_WORLD_TEST") {
        plumb::depot::carry(crate::catalog::carried::FILES);
        let root = env::var_os("PLUMB_WORLD_ROOT").unwrap();
        let (root, mode) = (Path::new(&root), mode.to_string_lossy());
        let frame = if mode == "source" {
            let first = prepare(root, true, false);
            fs::write(root.join("src/lib.rs"), "pub fn answer() -> u8 { 2 }\n").unwrap();
            super::tree::git(root, &["add", "src/lib.rs"], "world").unwrap();
            let next = prepare(root, true, false);
            assert_ne!(first.observation, next.observation);
            assert_ne!(first.proof, next.proof);
            assert!(Observation::read(root, &first.observation).is_err());
            assert!(Observation::read(root, &next.observation).is_ok());
            assert_eq!(first.material, next.material);
            let saved = fs::read_to_string(root.join("plumb.toml")).unwrap();
            fs::write(root.join("plumb.toml"), saved.replace("probe", "plumb")).unwrap();
            super::tree::git(root, &["add", "plumb.toml"], "self").unwrap();
            assert_eq!(prepare(root, false, true).depot, next.depot);
            fs::write(root.join("plumb.toml"), saved).unwrap();
            super::tree::git(root, &["add", "plumb.toml"], "restore").unwrap();
            next
        } else {
            prepare(root, false, false)
        };
        let out = Path::new(&env::var_os("PLUMB_HOME").unwrap()).join(format!("{mode}.json"));
        fs::write(out, serde_json::to_vec(&frame).unwrap()).unwrap();
        return;
    }
    let (home, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (home, root) = (home.path(), root.path());
    let git = |a: &[&str]| super::tree::git(root, a, "world fixture").unwrap();
    let origin = "https://github.com/Example/probe.git";
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", origin]);
    fs::create_dir(root.join("src")).unwrap();
    let manifest = "[package]\nname='probe'\nversion='0.1.0'\nedition='2024'\n";
    let config = "[identity]\nns='probe'\n[workflow.hash.guard]\nrust=['Cargo.toml','Cargo.lock','src']\nplumb=['Cargo.toml','Cargo.lock','src']\nectropy=['Cargo.toml','src']\n";
    fs::write(root.join("Cargo.toml"), manifest).unwrap();
    fs::write(root.join("plumb.toml"), config).unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn answer() -> u8 { 1 }\n").unwrap();
    let mut cargo = Command::new("cargo");
    cargo.args(["generate-lockfile", "--offline"]);
    assert!(cargo.current_dir(root).status().unwrap().success());
    git(&["add", "."]);
    let first = child(home, root, "source");
    fs::create_dir_all(home.join("overlay")).unwrap();
    fs::write(home.join("overlay/probe.txt"), "overlay\n").unwrap();
    let next = child(home, root, "overlay");
    assert_ne!(first.depot, next.depot);
    assert_ne!(first.proof, next.proof);
    assert_ne!(first.rust, next.rust);
    assert_eq!(first.material, next.material);
}
