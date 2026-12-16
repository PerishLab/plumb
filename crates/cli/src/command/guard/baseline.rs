use super::precommit::world::{Check, Prepared};
use crate::command::cache::transport::baseline::{self, Baseline, SCHEMA};
use std::path::Path;

pub(super) struct Admitted {
    baseline: Baseline,
}

pub(super) fn load(root: &Path, latest: bool, prepared: &Prepared) -> Option<Admitted> {
    if !latest || prepared.context.is_none() {
        return None;
    }
    let candidate = match staged(root) {
        Ok(Some(held)) => held,
        Ok(None) => return None,
        Err(error) => {
            crate::diagnostic::event(
                "runtime.baseline.rejected",
                || serde_json::json!({"reason": error}),
            );
            return None;
        }
    };
    match verify(root, prepared, candidate) {
        Ok(admitted) => Some(admitted),
        Err(reason) => {
            crate::diagnostic::event(
                "runtime.baseline.rejected",
                || serde_json::json!({"reason": reason}),
            );
            None
        }
    }
}

fn staged(root: &Path) -> Result<Option<Baseline>, String> {
    let home = crate::command::cache::home()?;
    if let Some(held) = baseline::read(&home)? {
        return Ok(Some(held));
    }
    if !token() {
        return Ok(None);
    }
    baseline::fetch(root)
}

fn token() -> bool {
    ["GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

pub(super) fn verify(
    root: &Path,
    prepared: &Prepared,
    baseline: Baseline,
) -> Result<Admitted, String> {
    if prepared.context.is_none() {
        return Err("runtime baseline requires immutable container context".into());
    }
    if baseline
        .schema
        .as_deref()
        .is_some_and(|schema| schema != SCHEMA)
        || baseline.run == 0
        || baseline.attempt == 0
    {
        return Err("runtime baseline metadata is invalid".into());
    }
    let repository = plumb::guard::Repository::new(root)?.repository;
    if baseline.repository != repository || baseline.guard.repository != repository {
        return Err("runtime baseline repository differs".into());
    }
    if baseline.tree != baseline.guard.tree {
        return Err("runtime baseline tree differs".into());
    }
    baseline.guard.validate()?;
    if baseline.guard.plumb != plumb::guard::producer() {
        return Err("runtime baseline plumb producer differs".into());
    }
    if baseline.guard.depot != prepared.depot
        || baseline.guard.depot != plumb::depot::rules()?.mark()
    {
        return Err("runtime baseline depot differs".into());
    }
    if baseline.guard.platform != plumb::config::platform() {
        return Err("runtime baseline platform differs".into());
    }
    if plumb::guard::Runtime::seal(&baseline.commit, &baseline.guard)? != baseline.digest {
        return Err("runtime baseline seal differs".into());
    }
    let Some(current) = prepared
        .resolution
        .as_ref()
        .filter(|resolution| resolution.context == "ci-latest")
    else {
        return Err("runtime baseline requires ci-latest resolution".into());
    };
    let Some(prior) = baseline.guard.resolution.as_ref() else {
        return Err("runtime baseline has no resolution".into());
    };
    if (&prior.context, &prior.packages) != (&current.context, &current.packages) {
        return Err("runtime baseline package resolution differs".into());
    }
    Ok(Admitted { baseline })
}

impl Admitted {
    pub(super) fn admit(&self, check: &Check) -> bool {
        if !eligible(check) {
            return false;
        }
        if !self
            .baseline
            .guard
            .actions
            .iter()
            .any(|action| action == &check.proof)
        {
            return false;
        }
        eprintln!(
            "guard reused {} (default-branch run {})",
            check.proof.name, self.baseline.run
        );
        crate::diagnostic::event("action.reused", || {
            serde_json::json!({
                "action": check.proof,
                "source": "default-branch-runtime",
                "run_id": self.baseline.run,
                "attempt": self.baseline.attempt,
                "baseline_commit": self.baseline.commit
            })
        });
        true
    }
}

pub(super) fn eligible(check: &Check) -> bool {
    !check.wildcard
        && check.proof.input != "*"
        && !matches!(check.proof.name.as_str(), "guard/plumb" | "guard/ectropy")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::cache::transport::Carrier;
    use plumb::guard::{Action, Descriptor, Runtime};
    use plumb::packages::{Package, Resolution};
    use std::process::Command;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .status()
                .unwrap();
            assert!(status.success());
        };
        git(&["init", "-q"]);
        git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/Example/probe.git",
        ]);
        dir
    }

    fn action(name: &str, byte: &str) -> Action {
        Action {
            name: name.into(),
            input: byte.repeat(64),
            world: byte.repeat(64),
        }
    }

    fn check(proof: Action, wildcard: bool) -> Check {
        Check {
            proof,
            commands: Vec::new(),
            exclusions: Vec::new(),
            execution: None,
            material: "m".repeat(64),
            protection: None,
            brand: None,
            specs: None,
            wildcard,
        }
    }

    fn resolution(tree: &str, version: &str) -> Resolution {
        Resolution {
            context: "ci-latest".into(),
            tree: tree.repeat(40),
            packages: vec![Package {
                ecosystem: "cargo".into(),
                name: "dep".into(),
                version: version.into(),
            }],
        }
    }

    fn fixture(root: &Path) -> (Prepared, Baseline) {
        plumb::depot::carry(crate::catalog::carried::FILES);
        let depot = plumb::depot::rules().unwrap().mark().to_string();
        let actions = vec![
            action("guard/rust", "1"),
            action("guard/lock", "2"),
            action("guard/test", "3"),
            action("guard/plumb", "4"),
            action("guard/ectropy", "5"),
        ];
        let guard = Descriptor::new(root, "a".repeat(40), actions.clone())
            .unwrap()
            .resolved(resolution("a", "1.0.0"))
            .unwrap();
        let commit = "c".repeat(40);
        let digest = Runtime::seal(&commit, &guard).unwrap();
        let baseline = Baseline {
            schema: Some(SCHEMA.into()),
            repository: "Example/probe".into(),
            run: 77,
            attempt: 1,
            tree: guard.tree.clone(),
            commit,
            guard,
            digest,
        };
        let checks = vec![
            check(actions[0].clone(), false),
            check(actions[1].clone(), false),
            check(actions[2].clone(), false),
            check(actions[3].clone(), true),
            check(actions[4].clone(), true),
        ];
        let prepared = Prepared {
            checks,
            resolution: Some(resolution("b", "1.0.0")),
            depot,
            material: "d".repeat(64),
            context: Some(Carrier {
                image: format!("sha256:{}", "e".repeat(64)),
            }),
            channels: None,
        };
        (prepared, baseline)
    }

    #[test]
    fn admission() {
        let dir = repo();
        let (prepared, baseline) = fixture(dir.path());
        let admitted = verify(dir.path(), &prepared, baseline).unwrap();
        assert!(admitted.admit(&prepared.checks[0]));
        assert!(admitted.admit(&prepared.checks[1]));
        assert!(admitted.admit(&prepared.checks[2]));
        assert!(!admitted.admit(&prepared.checks[3]));
        assert!(!admitted.admit(&prepared.checks[4]));
        assert!(!admitted.admit(&check(action("guard/plumb", "4"), false)));
        assert!(!admitted.admit(&check(action("guard/ectropy", "5"), false)));
        assert!(!admitted.admit(&check(action("guard/rust", "9"), false)));
        assert!(!admitted.admit(&check(action("guard/rust", "1"), true)));
    }

    #[test]
    fn rejections() {
        let dir = repo();
        let (mut prepared, baseline) = fixture(dir.path());
        assert!(load(dir.path(), false, &prepared).is_none());

        prepared.context = None;
        assert!(verify(dir.path(), &prepared, baseline.clone()).is_err());

        let (prepared, baseline) = fixture(dir.path());
        let mut wrong = baseline.clone();
        wrong.repository = "Example/other".into();
        assert!(verify(dir.path(), &prepared, wrong).is_err());

        let mut version = baseline.clone();
        version.guard.plumb = "0.0.1-other".into();
        assert!(verify(dir.path(), &prepared, version).is_err());

        let mut depot = baseline.clone();
        depot.guard.depot = "other-depot".into();
        assert!(verify(dir.path(), &prepared, depot).is_err());

        let mut tampered = baseline.clone();
        tampered.digest = "f".repeat(64);
        assert!(verify(dir.path(), &prepared, tampered).is_err());

        let mut drifted = prepared;
        drifted.resolution = Some(resolution("b", "2.0.0"));
        assert!(verify(dir.path(), &drifted, baseline).is_err());
    }
}
