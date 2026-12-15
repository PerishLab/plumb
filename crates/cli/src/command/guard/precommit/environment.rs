use plumb::config::{Binding, Contract, Environment};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const COMPILER: &str = "PLUMB_GUARD_COMPILER_CACHE";
const CONFIGURATION: &str = "PLUMB_CONFIGURATION";
const MARK: &str = "PLUMB_DEPOT_MARK";

pub(super) fn capture(
    root: &Path,
    programs: &[String],
    inputs: &[(OsString, OsString)],
) -> Result<Environment, String> {
    let inputs = inputs
        .iter()
        .filter(|(key, _)| {
            !key.to_string_lossy()
                .eq_ignore_ascii_case("NPM_CONFIG_USERCONFIG")
        })
        .cloned()
        .collect::<Vec<_>>();
    let families = programs
        .iter()
        .map(|program| crate::execution::family(program))
        .chain(["probe"])
        .collect::<std::collections::BTreeSet<_>>();
    let mut environment = crate::execution::contract("probe")?.capture([])?;
    for family in &families {
        environment = environment
            .combine(crate::execution::contract(family)?.capture(inputs.iter().cloned())?)?;
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    environment = environment.combine(bound(
        [("NPM_CONFIG_USERCONFIG".into(), Binding::Value(null.into()))].into(),
    )?)?;
    if families.contains("cargo") {
        if compiler()? {
            let tool = Binding::Tool {
                tool: "sccache".into(),
            };
            environment = environment.combine(bound(
                [
                    ("RUSTC_WRAPPER".into(), tool),
                    ("CARGO_INCREMENTAL".into(), Binding::Value("0".into())),
                ]
                .into(),
            )?)?;
        }
        inspect(root, &environment)?;
    }
    Ok(environment)
}

fn bound(bind: std::collections::BTreeMap<String, Binding>) -> Result<Environment, String> {
    Contract {
        inherit: Vec::new(),
        managed: Vec::new(),
        reject: Vec::new(),
        bind,
    }
    .capture([])
}

fn compiler() -> Result<bool, String> {
    match plumb::config::value(COMPILER).as_deref() {
        None => Ok(false),
        Some("sccache") => Ok(true),
        Some(value) => Err(format!("{COMPILER} must be sccache, not {value:?}")),
    }
}

pub(super) fn observed(
    environment: Environment,
    observation: Option<&plumb::packages::Observation>,
) -> Result<Environment, String> {
    let Some(observation) = observation else {
        return Ok(environment);
    };
    let value = serde_json::to_string(observation).map_err(|error| error.to_string())?;
    if value.len() > 8192 {
        return Err("package observation exceeds execution input bound".into());
    }
    environment.combine(bound(
        [("PLUMB_PACKAGES_OBSERVATION".into(), Binding::Value(value))].into(),
    )?)
}

pub(super) fn depot(
    environment: Environment,
    rules: &plumb::depot::Rules,
) -> Result<Environment, String> {
    let mark = rules.mark();
    if mark.trim().is_empty() {
        return Err("depot mark is empty".into());
    }
    let mut entries =
        std::collections::BTreeMap::from([(MARK.into(), Binding::Value(mark.into()))]);
    if let Some(pinned) = rules.pinned() {
        entries.insert(CONFIGURATION.into(), Binding::Value(pinned.encode()?));
    }
    environment.combine(bound(entries)?)
}

fn inspect(root: &Path, environment: &Environment) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve Cargo root: {error}"))?;
    crate::execution::inspect("cargo", &root, environment)?;
    let home = plumb::config::value("PLUMB_HOME")
        .map(PathBuf::from)
        .or_else(|| plumb::config::data("plumb"))
        .ok_or_else(|| "Cargo execution has no managed home".to_string())?;
    crate::execution::inspect("cargo", &home.join("tmp/guard"), environment)
}

pub(super) fn managed(environment: Environment, seat: &Path) -> Result<Environment, String> {
    let mut command = crate::cargo::command();
    command.env("CARGO_TARGET_DIR", seat);
    let entries = command
        .get_envs()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .map(|(key, value)| {
            let key = key.to_str().ok_or("managed Cargo key is not text")?.into();
            let val = value.to_str().ok_or("managed Cargo value is not text")?;
            Ok((key, Binding::Value(val.into())))
        })
        .collect::<Result<_, String>>()?;
    environment.combine(bound(entries)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed() {
        if std::env::var_os("PLUMB_MIXED_TEST").is_none() {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "command::guard::precommit::environment::tests::mixed",
                ])
                .env("PLUMB_MIXED_TEST", "child")
                .env("PLUMB_HOME", home.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        assert!(
            plumb::config::detached("git")
                .args(["init", "-q"])
                .arg(root.path())
                .status()
                .unwrap()
                .success()
        );
        let mut inputs = std::env::vars_os()
            .filter(|(key, _)| {
                let key = key.to_string_lossy().to_ascii_uppercase();
                !(key.starts_with("CARGO_") || key.starts_with("RUST"))
                    || matches!(key.as_str(), "RUSTUP_HOME" | "RUSTUP_TOOLCHAIN")
            })
            .collect::<Vec<_>>();
        inputs.push(("CARGO_HOME".into(), home.path().as_os_str().to_owned()));
        let credential = root.path().join("credential.npmrc");
        std::fs::write(
            &credential,
            "//npm.pkg.github.com/:_authToken=SYNTHETIC_ONLY_SAFE\n",
        )
        .unwrap();
        inputs.retain(|(key, _)| {
            !key.to_string_lossy()
                .eq_ignore_ascii_case("NPM_CONFIG_USERCONFIG")
        });
        inputs.push((
            "NPM_CONFIG_USERCONFIG".into(),
            credential.as_os_str().to_owned(),
        ));
        inputs.push(("WHARF_PACKAGES_TOKEN".into(), "SYNTHETIC_ONLY_ENV".into()));
        let programs = ["cargo", "rustc", "node", "pnpm"].map(str::to_string);
        let environment = capture(root.path(), &programs, &inputs).unwrap();
        let lease = super::super::cargo::Lease::new(root.path()).unwrap();
        let environment = managed(environment, &lease.root).unwrap();
        assert_eq!(environment.get("CARGO_TARGET_DIR"), lease.root.to_str());
        let execution = super::super::super::runtime::Controls::default()
            .execution("guard/web", environment, root.path(), &programs)
            .unwrap();
        std::fs::write(
            root.path().join("package.json"),
            r#"{"private":true,"scripts":{"probe":"node probe.cjs"}}"#,
        )
        .unwrap();
        std::fs::write(root.path().join("probe.cjs"),
            r#"const fs=require('node:fs');if(process.env.WHARF_PACKAGES_TOKEN)process.exit(10);let p=process.env.NPM_CONFIG_USERCONFIG||process.env.npm_config_userconfig;if(process.platform==='win32'&&p==='NUL')p=String.raw`\\.\NUL`;if(!p||fs.readFileSync(p,'utf8').includes('SYNTHETIC_ONLY_SAFE'))process.exit(11); const {spawnSync}=require('node:child_process'); if(!process.env.CARGO_TARGET_DIR)process.exit(9); const child=spawnSync('cargo',['--version'],{env:{...process.env,npm_config_node_gyp:'parent-generated'}}); process.stdout.write(child.stdout); process.stderr.write(child.stderr); process.exit(child.status ?? 8);"#).unwrap();
        let output = execution
            .command("pnpm")
            .unwrap()
            .args(["run", "probe"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("cargo "));
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(
            root.path().join("Cargo.toml"),
            "[package]\nname='mixed'\nversion='0.1.0'\nedition='2024'\n",
        )
        .unwrap();
        std::fs::write(root.path().join("build.rs"),
            r#"fn main(){assert!(std::env::var_os("WHARF_PACKAGES_TOKEN").is_none());let p=std::env::var("NPM_CONFIG_USERCONFIG").unwrap();assert!(!std::fs::read_to_string(p).unwrap().contains("SYNTHETIC_ONLY_SAFE"));assert!(std::process::Command::new("node").arg("--version").status().unwrap().success());}"#).unwrap();
        std::fs::write(root.path().join("src/main.rs"),
            r#"fn main(){assert!(std::env::var_os("CARGO_TARGET_DIR").is_some());println!("mixed-world");}"#).unwrap();
        let output = execution
            .command("cargo")
            .unwrap()
            .args(["run", "--offline"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("mixed-world"));
        assert!(lease.root.join("debug").is_dir());
        assert!(!root.path().join("target").exists());
        std::fs::create_dir(home.path().join(".cargo")).unwrap();
        std::fs::write(home.path().join("config.toml"), "[build]\njobs=1\n").unwrap();
        assert!(capture(root.path(), &programs, &inputs).is_err());
    }

    #[test]
    fn forward() {
        use plumb::depot::{Rules, sha, v3};
        let bytes = b"answer = 42\n".to_vec();
        let manifest = v3::Manifest::new(
            v3::Identity {
                product: "plumb".into(),
                channel: "stable".into(),
                version: "v0.163.0".into(),
                marker: v3::Marker {
                    name: "v0.163.0".into(),
                    sha256: "a".repeat(64),
                },
                kind: v3::Kind::Configuration,
            },
            vec![v3::Entry {
                path: "rules/catalog.toml".into(),
                sha256: sha(&bytes),
                size: bytes.len() as u64,
                media: "application/toml".into(),
                executable: false,
            }],
        )
        .unwrap();
        let pointer = v3::Pointer::new(
            &manifest,
            v3::Publication {
                source: "https://depot.plumb.perish.uk",
                prior: None,
                created: "2026-10-28T00:00:00Z".into(),
            },
        )
        .unwrap();
        let pinned = v3::Pinned::pointer(&pointer).unwrap();
        let encoded = pinned.encode().unwrap();
        let bodies = [("rules/catalog.toml".into(), bytes)].into_iter().collect();
        let bundle = v3::Bundle { manifest, bodies };
        let plain = depot(
            bound(Default::default()).unwrap(),
            &Rules::bundle(&bundle).unwrap(),
        )
        .unwrap();
        assert_eq!(plain.get(MARK), Some(pinned.generation.as_str()));
        assert!(plain.get(CONFIGURATION).is_none());
        let bound = depot(
            bound(Default::default()).unwrap(),
            &Rules::resolved(&bundle, pinned.clone()).unwrap(),
        )
        .unwrap();
        assert_eq!(bound.get(MARK), Some(pinned.generation.as_str()));
        assert_eq!(bound.get(CONFIGURATION), Some(encoded.as_str()));
    }
}
