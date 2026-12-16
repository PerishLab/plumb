#![cfg(target_os = "linux")]

use super::fixture::{Fixture, success, wharf};
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Output};

fn docker(dir: &Path, image: &Path) {
    let body = format!(
        "#!/bin/sh\neval \"id=\\$$#\"\nprintf '%s\\nsha256:%s\\n%s\\n' \"$id\" \"$(cat '{}')\" \"$(cat /etc/hostname)\"\n",
        image.display()
    );
    super::super::support::executable(&dir.join("docker"), &body);
}

fn counter(dir: &Path, name: &str, log: &Path, line: &str) {
    let body = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '{name} v0.1.0'; exit 0; fi\nprintf x >> '{}'\n{line}\n",
        log.display()
    );
    super::super::support::executable(&dir.join(name), &body);
}

fn commit(fixture: &Fixture, message: &str) {
    fixture.git(&["add", "."]);
    fixture.git(&[
        "-c",
        "user.name=Plumb Test",
        "-c",
        "user.email=plumb@example.invalid",
        "commit",
        "-qm",
        message,
    ]);
}

struct Seat {
    fixture: Fixture,
    tools: tempfile::TempDir,
    server: wharf::Wharf,
    plumb: std::path::PathBuf,
    ectropy: std::path::PathBuf,
    image: std::path::PathBuf,
}

impl Seat {
    fn new() -> Self {
        let fixture = Fixture::new();
        let tools = tempfile::tempdir().unwrap();
        let plumb = fixture.home.path().join("plumb.calls");
        let ectropy = fixture.home.path().join("ectropy.calls");
        let image = fixture.home.path().join("docker.image");
        docker(tools.path(), &image);
        counter(tools.path(), "plumb", &plumb, "[ \"$1\" = doctor ]");
        counter(tools.path(), "ectropy", &ectropy, "printf 'clean\\n'");
        let body = std::fs::read(tools.path().join("ectropy")).unwrap();
        let server = wharf::Wharf::serve(&[("ectropy", &body)], |_, _| {});
        fixture.put("plumb.toml", "[identity]\nns=\"probe\"\n");
        fixture.put(
            "Cargo.toml",
            "[workspace]\nmembers=[\"crates/probe\"]\nresolver=\"3\"\n",
        );
        fixture.put(
            "crates/probe/Cargo.toml",
            "[package]\nname=\"probe\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
        );
        fixture.put(
            "crates/probe/src/lib.rs",
            "pub fn answer() -> u8 {\n    42\n}\n",
        );
        fixture.put("AGENTS.md", "# Charter\n");
        commit(&fixture, "baseline");
        Self {
            fixture,
            tools,
            server,
            plumb,
            ectropy,
            image,
        }
    }

    fn run(&self, home: &Path, image: Option<&str>, diagnostic: Option<&Path>) -> Output {
        let path = std::env::var_os("PATH").unwrap();
        let path = std::env::join_paths(
            std::iter::once(self.tools.path().to_path_buf()).chain(std::env::split_paths(&path)),
        )
        .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_plumb"));
        command
            .args(["guard", ".", "--json"])
            .current_dir(self.fixture.root.path())
            .env("PLUMB_HOME", home)
            .env("PATH", path)
            .env("PLUMB_CONTROL_AUTHORITY", &self.server.base)
            .env("PLUMB_GUARD_STRENGTH", "full")
            .env("PLUMB_GUARD_BOUNDARY", "head")
            .env("PLUMB_GUARD_CACHE_RESERVE", "0")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env_remove("SCCACHE_DIR")
            .env_remove("RUSTC_WRAPPER");
        if let Some(diagnostic) = diagnostic {
            command.arg("--diagnostic").arg(diagnostic);
        }
        if let Some(image) = image {
            std::fs::write(&self.image, image).unwrap();
            command.env("PLUMB_GUARD_CONTAINER", "1".repeat(64));
        } else {
            command.env_remove("PLUMB_GUARD_CONTAINER");
        }
        command.output().unwrap()
    }

    fn calls(&self, path: &Path) -> usize {
        std::fs::read(path).unwrap_or_default().len()
    }
}

fn stage(home: &Path, report: &Value, run: u64) {
    let target = home.join("cache/transport/runtime-baseline.json");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    let baseline = json!({
        "schema": "plumb.runtime-baseline/v1",
        "repository": report["guard"]["repository"],
        "run": run,
        "attempt": 1,
        "tree": report["guard"]["tree"],
        "commit": report["commit"],
        "guard": report["guard"],
        "digest": report["digest"],
    });
    std::fs::write(target, serde_json::to_vec_pretty(&baseline).unwrap()).unwrap();
}

fn reset(home: &Path) {
    if home.exists() {
        std::fs::remove_dir_all(home).unwrap();
    }
    std::fs::create_dir_all(home).unwrap();
}

#[test]
fn reuse() {
    let seat = Seat::new();
    let image = "a".repeat(64);
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("plumb");
    reset(&home);
    let baseline = success(seat.run(&home, Some(&image), None));
    assert_eq!(baseline["ok"], true);

    seat.fixture.put("AGENTS.md", "# Updated Charter\n");
    commit(&seat.fixture, "docs only");

    reset(&home);
    stage(&home, &baseline, 42);
    let diag = root.path().join("diag.jsonl");
    let before = (seat.calls(&seat.plumb), seat.calls(&seat.ectropy));
    let output = seat.run(&home, Some(&image), Some(&diag));
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report = success(output);

    assert!(
        stderr.contains("guard reused guard/rust (default-branch run 42)"),
        "{stderr}"
    );
    assert!(
        stderr.contains("guard reused guard/test (default-branch run 42)"),
        "{stderr}"
    );
    assert!(!stderr.contains("guard guard/rust"), "{stderr}");
    assert!(!stderr.contains("guard guard/test"), "{stderr}");
    assert!(stderr.contains("guard guard/plumb"), "{stderr}");
    assert!(stderr.contains("guard guard/ectropy"), "{stderr}");
    assert_eq!(seat.calls(&seat.plumb), before.0 + 1);
    assert_eq!(seat.calls(&seat.ectropy), before.1 + 1);
    let raw = serde_json::to_vec(&report).unwrap();
    plumb::guard::Runtime::parse(&raw).unwrap();

    let events = std::fs::read_to_string(&diag).unwrap();
    assert!(events.contains("\"default-branch-runtime\""), "{events}");
    assert!(events.contains("\"run_id\":42"), "{events}");

    reset(&home);
    stage(&home, &baseline, 42);
    let uncontainerized = seat.run(&home, None, None);
    let stderr = String::from_utf8_lossy(&uncontainerized.stderr).into_owned();
    success(uncontainerized);
    assert!(!stderr.contains("guard reused"), "{stderr}");

    reset(&home);
    stage(&home, &baseline, 42);
    let other = "b".repeat(64);
    let mismatched = seat.run(&home, Some(&other), None);
    let stderr = String::from_utf8_lossy(&mismatched.stderr).into_owned();
    success(mismatched);
    assert!(!stderr.contains("guard reused"), "{stderr}");

    reset(&home);
    let mut bad = baseline.clone();
    bad["digest"] = Value::String("0".repeat(64));
    stage(&home, &bad, 42);
    let rejected = seat.run(&home, Some(&image), None);
    let stderr = String::from_utf8_lossy(&rejected.stderr).into_owned();
    success(rejected);
    assert!(!stderr.contains("guard reused"), "{stderr}");

    reset(&home);
    stage(&home, &baseline, 42);
    let miss = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(["cache", "transport", "--json", "--restore", "--fetch", "."])
        .current_dir(seat.fixture.root.path())
        .env("PLUMB_HOME", &home)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .output()
        .unwrap();
    assert!(miss.status.success());
    assert!(!home.join("cache/transport/runtime-baseline.json").exists());
    let after = seat.run(&home, Some(&image), None);
    let stderr = String::from_utf8_lossy(&after.stderr).into_owned();
    success(after);
    assert!(!stderr.contains("guard reused"), "{stderr}");

    readonly(&seat, &home, &baseline, &image);

    seat.fixture.put(
        "crates/probe/src/lib.rs",
        "pub fn answer() -> u8 {\n    99\n}\n",
    );
    commit(&seat.fixture, "edit rust");
    reset(&home);
    stage(&home, &baseline, 42);
    let rerun = seat.run(&home, Some(&image), None);
    let stderr = String::from_utf8_lossy(&rerun.stderr).into_owned();
    success(rerun);
    assert!(!stderr.contains("guard reused"), "{stderr}");
    assert!(stderr.contains("guard guard/rust"), "{stderr}");
    assert!(stderr.contains("guard guard/test"), "{stderr}");
}

fn readonly(seat: &Seat, home: &Path, baseline: &Value, image: &str) {
    use std::os::unix::fs::PermissionsExt as _;

    reset(home);
    let seed = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(["cache", "transport", "--json", "--restore", "."])
        .current_dir(seat.fixture.root.path())
        .env("PLUMB_HOME", home)
        .output()
        .unwrap();
    assert!(seed.status.success());

    stage(home, baseline, 42);
    let dir = home.join("cache/transport");
    let file = dir.join("runtime-baseline.json");
    let marker = home.join("state/guard/runtime-baseline.stale");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    if tempfile::NamedTempFile::new_in(&dir).is_err() {
        let miss = Command::new(env!("CARGO_BIN_EXE_plumb"))
            .args(["cache", "transport", "--json", "--restore", "--fetch", "."])
            .current_dir(seat.fixture.root.path())
            .env("PLUMB_HOME", home)
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .output()
            .unwrap();
        assert!(miss.status.success());
        assert!(file.is_file());
        assert!(marker.is_file());

        let locked = seat.run(home, Some(image), None);
        let stderr = String::from_utf8_lossy(&locked.stderr).into_owned();
        success(locked);
        assert!(!stderr.contains("guard reused"), "{stderr}");

        std::fs::remove_file(&marker).unwrap();
        let direct = seat.run(home, Some(image), None);
        let stderr = String::from_utf8_lossy(&direct.stderr).into_owned();
        success(direct);
        assert!(!stderr.contains("guard reused"), "{stderr}");
    }

    std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
    std::fs::write(&marker, b"stale\n").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let marked = seat.run(home, Some(image), None);
    let stderr = String::from_utf8_lossy(&marked.stderr).into_owned();
    success(marked);
    assert!(!stderr.contains("guard reused"), "{stderr}");
}
