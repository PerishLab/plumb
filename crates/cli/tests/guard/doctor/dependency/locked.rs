use serde_json::Value;
#[cfg(unix)]
use std::process::Command;
use std::process::Output;

#[cfg(unix)]
fn fixture() -> tempfile::TempDir {
    let root = super::super::fixture();
    let declaration = std::fs::read_to_string(root.path().join("plumb.toml")).unwrap();
    std::fs::write(
        root.path().join("plumb.toml"),
        format!("{declaration}\n[[layout.file]]\nname=['package.json','pnpm-lock.yaml']\n"),
    )
    .unwrap();
    std::fs::write(
        root.path().join("package.json"),
        r#"{"dependencies":{"@perishlab/design":"0"}}"#,
    )
    .unwrap();
    std::fs::write(
        root.path().join("pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      '@perishlab/design':\n        specifier: '0'\n        version: 0.3.14(svelte@5.0.0)\npackages:\n  '@perishlab/design@0.3.14': {}\n",
    )
    .unwrap();
    let status = Command::new("git")
        .args(["add", "."])
        .current_dir(root.path())
        .status()
        .unwrap();
    assert!(status.success());
    root
}

#[cfg(unix)]
fn stub(body: &str) -> (tempfile::TempDir, std::ffi::OsString) {
    let tools = tempfile::tempdir().unwrap();
    let existing = std::env::var_os("PATH").unwrap();
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then PATH={} exec pnpm \"$@\"; fi\n{body}\n",
        quote(&existing.to_string_lossy())
    );
    crate::support::executable(&tools.path().join("pnpm"), &script);
    let mut paths = vec![tools.path().to_path_buf()];
    paths.extend(std::env::split_paths(&existing));
    (tools, std::env::join_paths(paths).unwrap())
}

#[cfg(unix)]
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn run(args: &[&str], path: Option<&std::ffi::OsStr>) -> Output {
    let home = crate::support::home();
    let mut command = crate::support::plumb();
    command
        .args(args)
        .env_remove("PLUMB_RELEASE_VERSION")
        .env_remove("WHARF_PACKAGES_TOKEN")
        .env_remove("PLUMB_PACKAGES_OBSERVATION")
        .env(
            "NPM_CONFIG_USERCONFIG",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("PLUMB_HOME", home.path());
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command.output().unwrap()
}

#[cfg(unix)]
#[test]
fn lagging() {
    let root = fixture();
    let target = root.path().to_str().unwrap();
    let (_tools, path) = stub("printf '\"0.3.15\"'");

    let human = run(&["doctor", target], Some(&path));
    let said = String::from_utf8_lossy(&human.stdout);
    assert!(!human.status.success(), "{said}");
    assert!(
        said.contains(
            "out of true: npm @perishlab/design resolves to 0.3.14, stable latest is 0.3.15"
        ),
        "{said}"
    );

    let json = run(&["doctor", "--json", target], Some(&path));
    assert!(!json.status.success());
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["summary"]["out_of_true"], 1, "{report}");
    assert_eq!(report["summary"]["lagging"], 1);
    assert_eq!(report["shape"]["dependencies"][0]["status"], "lagging");
    assert_eq!(report["shape"]["dependencies"][0]["latest"], "0.3.15");

    let human = run(&["doctor", "--locked", target], Some(&path));
    let said = String::from_utf8_lossy(&human.stdout);
    assert!(human.status.success(), "{said}");
    assert!(
        said.contains("noted: npm @perishlab/design is locked at 0.3.14, stable latest is 0.3.15; the organization Guard late-binds it [package.json]"),
        "{said}"
    );
    assert!(said.contains("1 lagging first-party"), "{said}");
    assert!(!said.contains("out of true:"), "{said}");

    let json = run(&["doctor", "--locked", "--json", target], Some(&path));
    assert!(json.status.success());
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["summary"]["out_of_true"], 0);
    assert_eq!(report["summary"]["blind"], 0);
    assert_eq!(report["summary"]["lagging"], 1);
    assert_eq!(report["shape"]["dependencies"][0]["status"], "lagging");
    assert_eq!(report["shape"]["dependencies"][0]["latest"], "0.3.15");
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| {
                finding["code"] == "deps.first-party-stable-latest" && finding["grade"] == "noted"
            })
    );
}

#[test]
fn structural() {
    let root = super::super::fixture();
    let declaration = root.path().join("plumb.toml");
    let base = std::fs::read_to_string(&declaration).unwrap();
    std::fs::write(
        &declaration,
        format!("{base}\n[ectropy.limit]\nblock = 99\n"),
    )
    .unwrap();
    let target = root.path().to_str().unwrap();

    let output = run(&["doctor", "--locked", "--json", target], None);
    assert!(!output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["summary"]["out_of_true"], 1, "{report}");
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| {
                finding["code"] == "structure.ectropy-policy" && finding["grade"] == "out of true"
            })
    );
}

#[cfg(unix)]
fn mentions(evidence: &str, status: &str) -> bool {
    let credentials = evidence.contains("NPM_CONFIG_USERCONFIG") && evidence.contains("runseal");
    evidence.contains(status)
        && credentials
        && evidence.contains("not a repository manifest defect")
}

#[cfg(unix)]
#[test]
fn unauthenticated() {
    let root = fixture();
    let target = root.path().to_str().unwrap();
    for (status, script) in [
        (
            "HTTP 401",
            "echo 'ERR_PNPM_FETCH_401 GET https://npm.pkg.github.com/@perishlab%2fdesign: Unauthorized - 401' >&2\nexit 1",
        ),
        (
            "HTTP 403",
            "echo '{\"error\":{\"code\":\"E403\",\"summary\":\"Forbidden\"}}'\nexit 1",
        ),
    ] {
        let (_tools, path) = stub(script);
        for locked in [false, true] {
            let mut plain = vec!["doctor"];
            let mut encoded = vec!["doctor", "--json"];
            if locked {
                plain.push("--locked");
                encoded.push("--locked");
            }
            plain.push(target);
            encoded.push(target);

            let human = run(&plain, Some(&path));
            let said = String::from_utf8_lossy(&human.stdout);
            assert!(!human.status.success(), "{said}");
            assert!(said.contains("(latest unknown)"), "{said}");
            assert!(mentions(&said, status), "{said}");

            let json = run(&encoded, Some(&path));
            assert!(!json.status.success());
            let report: Value = serde_json::from_slice(&json.stdout).unwrap();
            assert_eq!(report["ok"], false);
            assert_eq!(report["summary"]["blind"], 1);
            assert_eq!(report["summary"]["out_of_true"], 0, "{report}");
            assert_eq!(report["summary"]["lagging"], 0);
            assert!(report["shape"]["dependencies"][0]["latest"].is_null());
            assert_eq!(report["shape"]["dependencies"][0]["status"], "unknown");
            assert!(
                report["findings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|finding| {
                        let evidence = finding["evidence"].as_str().unwrap_or("");
                        finding["code"] == "deps.first-party-stable-latest"
                            && finding["grade"] == "blind"
                            && mentions(evidence, status)
                    })
            );
        }
    }
}
