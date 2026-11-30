use super::fixture::{Fixture, success};
use serde_json::Value;
use std::process::Output;

fn actions(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| line.strip_prefix("guard guard/"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn order() {
    for (run, head) in [
        (Fixture::run as fn(&Fixture) -> Output, false),
        (Fixture::head, true),
    ] {
        let fixture = Fixture::new();
        fixture.infer();
        let failure = fixture.home.path().join("fail");
        std::fs::write(&failure, "fail").unwrap();
        let failed = run(&fixture);
        assert!(!failed.status.success());
        assert_eq!(actions(&failed), ["ectropy"]);
        let error = String::from_utf8_lossy(&failed.stderr);
        if head {
            let refusal: Value = serde_json::from_slice(&failed.stdout).unwrap();
            assert_eq!(refusal["ok"], false);
            assert!(refusal.get("guard").is_none());
            assert!(
                refusal["message"]
                    .as_str()
                    .unwrap()
                    .contains("ectropy . failed")
            );
        } else {
            assert!(failed.stdout.is_empty());
            assert!(error.contains("ectropy . failed"), "{error}");
        }
        std::fs::remove_file(failure).unwrap();

        let passed = run(&fixture);
        assert_eq!(actions(&passed), ["ectropy", "rust", "test", "plumb"]);
        let report = success(passed);
        let proof = if head { &report["guard"] } else { &report };
        let names = proof["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|action| action["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            ["guard/rust", "guard/test", "guard/plumb", "guard/ectropy"]
        );

        let cached = run(&fixture);
        assert!(actions(&cached).is_empty());
        assert_eq!(success(cached), report);
        assert_eq!(fixture.calls(), 2);
    }
}
