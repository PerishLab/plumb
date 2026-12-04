use std::path::Path;
use std::process::Command;

pub(super) const LIMIT: &str = r#"
rule = "structure.ectropy-policy"

[limit]
block = 4
fanout = 10
file = 300
markup = 8
param = 4
path = 3

[comment]
allow = false

[word]
single = true
"#;

pub(super) const SCAN: &str = r#"
rule = "structure.ectropy-policy"

[[set]]
name = "crates-rust"
include = ["crates/**/*.rs"]
exclude = ["**/target/**"]
roots = ["crates/*/src", "crates/*/tests"]

[[set]]
name = "crates-ts"
include = ["crates/**/*.ts", "crates/**/*.tsx"]
exclude = ["**/target/**", "**/node_modules/**"]
roots = ["crates/*/src", "crates/*/tests"]
derive = ["crates/*"]

[[set]]
name = "docs-md"
include = ["docs/**/*.md"]
roots = ["docs"]

[[set]]
name = "skills-md"
include = ["skills/**/*.md"]
roots = ["skills/*"]

[[set]]
name = "web-components-banned"
bans = ["apps/web/src/lib/components/**"]

[[set]]
name = "apps-web"
include = ["apps/**/*.ts"]
roots = ["apps/*/src", "apps/*/tests"]

[[set]]
name = "apps-web-svelte"
include = ["apps/**/*.svelte"]
exclude = ["**/.svelte-kit/**"]

[[set]]
name = "apps-web-tsx"
include = ["apps/**/*.tsx"]

[[set]]
name = "packages-web"
include = ["packages/**/*.ts"]
roots = ["packages/*/src"]

[[set]]
name = "packages-web-svelte"
include = ["packages/**/*.svelte"]
exclude = ["**/.svelte-kit/**"]

[[set]]
name = "packages-web-tsx"
include = ["packages/**/*.tsx"]
"#;

pub(super) const SHAPE: &str = r#"
[[shape]]
when = ["crates"]
use = ["rule://scan/crates-rust"]
tsx = ["rule://scan/crates-ts"]

[[shape]]
when = ["docs"]
use = ["rule://scan/docs-md"]

[[shape]]
when = ["skills"]
use = ["rule://scan/skills-md"]

[[shape]]
when = ["apps/web/src/lib/components"]
use = ["rule://scan/web-components-banned"]

[[web]]
seat = "apps"
use = ["rule://scan/apps-web"]
svelte = ["rule://scan/apps-web-svelte"]
tsx = ["rule://scan/apps-web-tsx"]

[[web]]
seat = "packages"
use = ["rule://scan/packages-web"]
svelte = ["rule://scan/packages-web-svelte"]
tsx = ["rule://scan/packages-web-tsx"]
"#;

const DEPS: &str = "blacklist = [\"@stylexjs/stylex\"]\n\n[loader]\nrule = \"deps.environment-loader-absent\"\nrefused = [\"dotenvy\"]\n";

pub(super) fn govern(root: &Path) {
    let status = Command::new("git")
        .args([
            "-C",
            root.to_str().expect("path should be utf8"),
            "init",
            "-q",
        ])
        .status()
        .expect("git should run");
    assert!(status.success(), "fixture should become a repository");
}

pub(super) fn run(root: &Path) -> String {
    let home = root.join(".plumb-test-home");
    stock(&home, LIMIT, SCAN, SHAPE);
    let output = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(["doctor", root.to_str().expect("path should be utf8")])
        .env("PLUMB_HOME", home)
        .output()
        .expect("plumb should run");
    String::from_utf8_lossy(&output.stdout).to_string()
}

pub(super) fn policy(root: &Path, write: bool) -> std::process::Output {
    let home = root.join(".plumb-test-home");
    stock(&home, LIMIT, SCAN, SHAPE);
    let mut command = Command::new(env!("CARGO_BIN_EXE_plumb"));
    command.args(["policy", root.to_str().expect("path should be utf8")]);
    command.env("PLUMB_HOME", home);
    if write {
        command.arg("--write");
    }
    command.output().expect("plumb should run")
}

pub(super) fn stock(home: &Path, limit: &str, scan: &str, shape: &str) {
    crate::support::widths(home);
    for (path, body) in [
        ("rules/atoms/limit.toml", limit),
        ("rules/atoms/scan.toml", scan),
        ("rules/suites/shape.toml", shape),
        ("rules/atoms/deps.toml", DEPS),
    ] {
        let target = home.join("overlay").join(path);
        std::fs::create_dir_all(target.parent().expect("overlay parent")).expect("overlay seat");
        std::fs::write(target, body).expect("overlay rule");
    }
}

#[test]
fn blacklist() {
    let scratch = tempfile::tempdir().expect("fixture parent should be made");
    let root = scratch.path().join("plumb-blacklist");
    std::fs::create_dir_all(root.join("apps/web")).expect("fixture should be made");
    std::fs::write(
        root.join("apps/web/package.json"),
        r#"{"dependencies":{"@stylexjs/stylex":"0.15.0"}}"#,
    )
    .expect("manifest should be written");
    let out = run(&root);
    let manifest = Path::new("apps").join("web").join("package.json");
    let line = format!(
        "{} depends on blacklisted styling package @stylexjs/stylex",
        manifest.display()
    );
    assert!(out.contains(&line), "{out}");
}

#[test]
fn ban() {
    let scratch = tempfile::tempdir().expect("fixture parent should be made");
    let root = scratch.path().join("plumb-policy-ban");
    std::fs::create_dir_all(root.join("apps/web/src/lib/components"))
        .expect("fixture should be made");
    std::fs::write(root.join("ectropy.toml"), "").expect("policy should be written");
    let out = run(&root);
    assert!(
        out.contains("missing ectropy style ban apps/web/src/lib/components/**"),
        "{out}"
    );
}

#[test]
fn blind() {
    let scratch = tempfile::tempdir().expect("fixture parent should be made");
    let root = scratch.path().join("plumb-blind");
    std::fs::create_dir_all(&root).expect("fixture should be made");
    govern(&root);
    std::fs::write(root.join("runseal.toml"), "").expect("profile should be made");
    std::fs::write(root.join("ectropy.toml"), "[limit\n").expect("policy should be written");
    let out = run(&root);
    assert!(out.contains("blind:"), "{out}");
    assert!(out.contains("cannot read ectropy.toml"), "{out}");
}

#[test]
fn allowance() {
    let scratch = tempfile::tempdir().expect("fixture parent should be made");
    let root = scratch.path().join("plumb-allowance");
    std::fs::create_dir_all(&root).expect("fixture should be made");
    govern(&root);
    let policy = r#"
[scan]
include = []
exclude = []
[module]
roots = []
[limit]
block = 4
path = 3
param = 4
markup = 8
file = 300
fanout = 10
[comment]
allow = false
[word]
single = true
[[grant]]
syntax = "style"
paths = ["packages/react-components/**"]
"#;
    std::fs::write(root.join("ectropy.toml"), policy).expect("policy should be written");
    let out = run(&root);
    assert!(!out.contains("out of true:"), "{out}");
}

#[test]
fn reconciliation() {
    let scratch = tempfile::tempdir().expect("fixture parent should be made");
    let root = scratch.path().join("plumb-policy-reconciliation");
    std::fs::create_dir_all(root.join("apps/web/src/lib/components"))
        .expect("fixture should be made");
    std::fs::create_dir_all(root.join("apps/web/tests")).expect("fixture should be made");
    std::fs::create_dir_all(root.join("skills/plumb")).expect("fixture should be made");
    std::fs::write(root.join("apps/web/vite.config.ts"), "").expect("fixture should be made");
    std::fs::write(
        root.join("ectropy.toml"),
        r#"
[scan]
include = ["old"]

[[grant]]
syntax = "style"
paths = ["packages/react-components/**"]

[[grant]]
syntax = "environment"
paths = ["apps/web/vite.config.ts"]

[[boundary]]
paths = ["apps/web/vite.config.ts"]
note = "vite config"
allow = ["path"]

[[vocabulary.term]]
name = "vite_config"
description = "fixture"
"#,
    )
    .expect("policy should be written");
    let output = policy(&root, true);
    assert!(output.status.success(), "{output:?}");
    let text = std::fs::read_to_string(root.join("ectropy.toml"))
        .expect("reconciled policy should be readable");
    let out = run(&root);
    assert!(text.contains("apps/**/*.ts"), "{text}");
    assert!(text.contains("apps/web/vite.config.ts"), "{text}");
    assert!(text.contains("packages/react-components/**"), "{text}");
    assert!(text.contains("apps/web/src/lib/components/**"), "{text}");
    assert!(text.contains("skills/**/*.md"), "{text}");
    assert!(text.contains("skills/*"), "{text}");
    assert!(text.contains("name = \"vite_config\""), "{text}");
    assert!(!out.contains("missing ectropy"), "{out}");
    assert!(!out.contains("unexpected ectropy"), "{out}");
}

mod crates;
mod js;
mod loader;
mod overlay;
mod seat;
mod section;
mod tools;
mod web;
mod wrappers;
