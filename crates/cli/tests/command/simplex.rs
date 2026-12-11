#[cfg(unix)]
mod follow;
#[cfg(unix)]
mod guard;

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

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
        let mut dirs = vec![home.join("tools"), bin.to_path_buf()];
        if let Some(existing) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&existing));
        }
        let path = std::env::join_paths(dirs).expect("PATH");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plumb"));
        cmd.args(args)
            .current_dir(self.0)
            .env("PATH", path)
            .env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, home)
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
fn retired() {
    let fixture = tempfile::tempdir().unwrap();
    let seat = Seat(fixture.path());
    let root = seat.0.to_str().unwrap();
    seat.git(&["init", "-q", "-b", "feature/specs"]);
    seat.write("simplex.toml", "schema = 'simplex.workspace/v1'\n");
    for release in ["", "[release.specs]\nversion = 'v0.1.0'\n"] {
        seat.write(
            "plumb.toml",
            &format!("[identity]\nns = 'parcel'\n[simplex.specs]\nversion = 'v0.1.0'\n{release}"),
        );
        seat.git(&["add", "."]);
        let (status, _, _) = seat.invoke(&["doctor", root, "--json"]);
        assert_eq!(status, 1);
        let findings = seat.findings();
        assert!(
            findings.iter().any(|(code, detail)| {
                code == "release.spec-declared"
                    && detail.contains("[simplex.specs]")
                    && detail.contains("plumb cookbook release.spec-declared")
            }),
            "{findings:?}"
        );
        let (status, _, error) = seat.invoke(&["guard", root, "--json"]);
        assert_eq!(status, 1, "{error}");
        assert!(
            error.contains("plumb cookbook release.spec-declared"),
            "{error}"
        );
    }
    let (status, help, _) = seat.invoke(&["cookbook", "release.spec-declared"]);
    assert_eq!(status, 0);
    assert!(help.contains("[release.specs]"));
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

    seat.write("lemmas/parcel/simplex.toml", &manifest(""));
    seat.write("tools/guard.sx", "pub fn main() -> i64 { 0 }\n");
    seat.write(
        "simplex.toml",
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\ntools = [\"guard\"]\nmembers = [\"tools/guard\", \"lemmas/..\\\\tools\"]\n",
    );
    seat.write(
        "plumb.toml",
        "[identity]\nns = \"simplex\"\n[[layout.seat]]\npath = \"lemmas/*\"\n[[layout.seat]]\npath = \"tools\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\nbinaries = [\"probe\"]\ntargets = [\"x86_64-unknown-linux-gnu\"]\n[release.simplex]\n",
    );
    seat.write("apps/probe/main.sx", "pub fn main() -> i64 { 0 }\n");
    seat.git(&["add", "."]);
    let findings = seat.findings();
    let msgs: Vec<String> = findings
        .iter()
        .filter(|(c, _)| c == "deps.simplex-channel-admitted")
        .map(|(_, t)| t.clone())
        .collect();
    assert!(
        msgs.iter().any(|m| m.contains("forbids tools/")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter()
            .any(|m| m.contains("simplex.toml forbids tools")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter()
            .any(|m| m.contains("lemmas/<name> or apps/<name>")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("lemmas/..\\tools")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("forbids layout seat tools")),
        "{msgs:?}"
    );
    assert!(
        findings
            .iter()
            .any(|(_, t)| t.contains("[release.simplex] forbids tools/")),
        "{findings:?}"
    );
}
