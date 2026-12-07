use crate::configuration::support;
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

const SPEC: &str = "[identity]\nns = \"simplex\"\n\
    [[layout.seat]]\npath = \"lemmas/*\"\nanchor = [\"simplex.toml\"]\n\
    [[layout.seat]]\npath = \"apps/*\"\nanchor = [\"main.sx\"]\n\
    [[layout.seat]]\npath = \"tools\"\nanchor = [\"guard.sx\"]\n\
    [[layout.file]]\nname = [\"simplex.toml\"]\n\
    [release]\nauthority = \"https://releases.simplex.perish.uk\"\n\
    binaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\n";

const MARK: &str = "pub fn mark() -> i64 {\n    42\n}\n";
const ENTRY: &str = "import parcel.mark\n\npub fn main() -> i64 {\n    mark.mark() - 42\n}\n";
const WORKSPACE: &str = "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\napps = [\"probe\"]\ntools = [\"guard\"]\n";
const DEP: &str = "\n[dependencies]\ncore = { scope = \"perish\", name = \"core\", version = \"0.1.0\", channel = \"stable\" }\n";

struct Seat<'a>(&'a Path);

impl Seat<'_> {
    fn git(&self, args: &[&str]) {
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
        assert!(out.status.success(), "{args:?}");
    }

    fn write(&self, rel: &str, body: &str) {
        let path = self.0.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    fn invoke(&self, args: &[&str]) -> (i32, String, String) {
        let home = tempfile::tempdir().unwrap();
        let output = self.run(home.path(), args, None);
        (
            output.status.code().unwrap_or(2),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    fn findings(&self) -> Vec<(String, String)> {
        let (_, body, _) = self.invoke(&["doctor", "--json", self.0.to_str().unwrap()]);
        let report: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        report["findings"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|item| {
                Some((
                    item["code"].as_str()?.into(),
                    item["evidence"].as_str()?.into(),
                ))
            })
            .collect()
    }

    fn run(&self, home: &Path, args: &[&str], store: Option<&Path>) -> Output {
        let bin = Path::new(env!("CARGO_BIN_EXE_plumb")).parent().unwrap();
        let path = format!(
            "{}:{}:{}",
            home.join("tools").display(),
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plumb"));
        cmd.args(args)
            .current_dir(self.0)
            .env("PATH", path)
            .env("PLUMB_HOME", home)
            .env("PLUMB_FAMILY_WIDTHS", home.join("widths.json"));
        match store {
            Some(dir) => cmd.env("SIMPLEX_HOME", dir),
            None => cmd.env_remove("SIMPLEX_HOME"),
        };
        cmd.output().expect("plumb")
    }
}

fn manifest(extra: &str) -> String {
    format!(
        "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"parcel\"\nversion = \"0.1.0\"\nchannel = \"stable\"\n{extra}"
    )
}

#[test]
fn lifecycle() {
    let fixture = tempfile::tempdir().unwrap();
    let seat = Seat(fixture.path());
    seat.write("simplex.toml", "");
    seat.write("apps/simplex/main.sx", "");
    seat.write("lemmas/cli/process.sx", "");
    seat.write("CHANGELOG.md", "notes\n");
    seat.write(
        "plumb.toml",
        "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = [\"simplex\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\nbootstrap = true\n",
    );
    seat.git(&["init", "-q", "-b", "main"]);
    seat.git(&["add", "."]);
    seat.git(&["commit", "-q", "-m", "simplex"]);
    seat.git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/PerishLab/simplex.git",
    ]);
    let (code, body, error) = seat.invoke(&["doctor", "--json", seat.0.to_str().unwrap()]);
    assert!(error.is_empty() || !error.contains("Cargo.toml"), "{error}");
    let report: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    for finding in report["findings"].as_array().cloned().unwrap_or_default() {
        let evidence = finding["evidence"].as_str().unwrap_or("");
        assert!(!evidence.contains("Cargo.toml without target"), "{body}");
        assert!(!evidence.contains("require a Cargo library"), "{body}");
        assert!(!evidence.contains("[release.simplex]"), "{body}");
    }
    let ships = report["shape"]["publishes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let named: Vec<&str> = ships.iter().filter_map(Value::as_str).collect();
    assert!(
        named.contains(&"binary") && named.contains(&"simplex"),
        "{body} code={code}"
    );
    let (_, _, owed) = seat.invoke(&["release", "owed"]);
    assert!(
        !owed.contains("Cargo.toml") && !owed.contains("skill lodged"),
        "{owed}"
    );
}

#[test]
fn admission() {
    let fixture = tempfile::tempdir().unwrap();
    let seat = Seat(fixture.path());
    seat.write(
        "simplex.toml",
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\n",
    );
    seat.write(
        "lemmas/parcel/simplex.toml",
        &manifest("\n[dependencies]\ncore = { scope = \"perish\", name = \"core\", version = \"0.1.0\", channel = \"stable\" }\nlocal = { workspace = \"*\" }\n"),
    );
    seat.git(&["init", "-q", "-b", "main"]);
    seat.git(&["add", "."]);
    assert!(
        !seat
            .findings()
            .iter()
            .any(|(c, _)| c == "deps.simplex-channel-admitted")
    );
    seat.write("simplex.lock", "forbidden\n");
    assert!(
        seat.findings()
            .iter()
            .any(|(c, t)| c == "deps.simplex-channel-admitted" && t.contains("simplex.lock"))
    );
    std::fs::remove_file(seat.0.join("simplex.lock")).unwrap();
    seat.write(
        "lemmas/parcel/simplex.toml",
        &manifest("\n[dependencies]\ncore = { scope = \"foreign\", name = \"core\", version = \"0.1.0\", channel = \"beta\" }\nfuzzy = \"^0.1.0\"\n"),
    );
    let msgs: Vec<String> = seat
        .findings()
        .into_iter()
        .filter(|(c, _)| c == "deps.simplex-channel-admitted")
        .map(|(_, t)| t)
        .collect();
    assert!(
        msgs.iter().any(|m| m.contains("outside controlled scopes")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter()
            .any(|m| m.contains("uses channel beta, expected stable")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("exact 4-tuple table")),
        "{msgs:?}"
    );
}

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
    seat.write("lemmas/core/mark.sx", "pub fn mark() -> i64 {\n    1\n}\n");
    let out = Command::new("simplex")
        .args(["publish", "lemmas/core", "--home", store.to_str().unwrap()])
        .current_dir(dep.path())
        .output()
        .unwrap();
    assert!(out.status.success());
}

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
        ("tools/guard.sx", ENTRY),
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
        "pub fn mark() -> i64 {\n        42\n}\n",
        "pub fn mark() -> i64 { ... }\n",
    ] {
        seat.write("lemmas/parcel/mark.sx", bad);
        seat.git(&["add", "lemmas/parcel/mark.sx"]);
        assert!(!seat.run(home.path(), &["guard"], None).status.success());
    }
    seat.write("lemmas/parcel/mark.sx", MARK);
    let store = tempfile::tempdir().unwrap();
    publish(store.path());
    seat.write("lemmas/parcel/simplex.toml", &manifest(DEP));
    seat.git(&["add", "."]);
    let missing = seat.run(home.path(), &["guard"], None);
    assert!(
        !missing.status.success()
            && String::from_utf8_lossy(&missing.stderr).contains("SIMPLEX_HOME")
    );
    let tar = store
        .path()
        .join("store/perish/core/0.1.0/stable/source.tar");
    let saved = std::fs::read(&tar).unwrap();
    std::fs::write(&tar, b"tampered").unwrap();
    let bad = seat.run(home.path(), &["guard"], Some(store.path()));
    assert!(
        !bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("digest mismatch")
    );
    std::fs::write(&tar, saved).unwrap();
    let good = seat.run(home.path(), &["guard", "--json"], Some(store.path()));
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
}
