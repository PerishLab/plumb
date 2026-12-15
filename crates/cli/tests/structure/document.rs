use crate::fixture;
use crate::support::{CHARTER, overlay, plumb};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const ATOM: &str = "rules/atoms/document.toml";
const SKELETON: &str = "document.charter-skeleton";
const WHITELIST: &str = "document.unstructured-whitelist";
const WRONG: &str = "out of true";

struct Specimen(tempfile::TempDir);

impl Specimen {
    fn new() -> Self {
        Self(fixture())
    }

    fn git(&self, args: &[&str]) {
        assert!(
            Command::new("git")
                .current_dir(self.0.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self.git(&["add", name]);
    }

    fn findings(&self, home: &Path) -> Vec<(String, String)> {
        let output = plumb()
            .args(["doctor", "--json"])
            .arg(self.0.path())
            .env("PLUMB_HOME", home)
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{error}: {}", String::from_utf8_lossy(&output.stderr)));
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|finding| {
                let code = finding["code"].as_str().unwrap();
                code.starts_with("document.").then(|| {
                    (
                        code.to_owned(),
                        finding["grade"].as_str().unwrap().to_owned(),
                    )
                })
            })
            .collect()
    }

    fn expect(&self, home: &Path, wanted: &[(&str, &str)]) {
        let mut actual = self.findings(home);
        actual.sort();
        let actual = actual
            .iter()
            .map(|(code, grade)| (code.as_str(), grade.as_str()))
            .collect::<Vec<_>>();
        let mut wanted = wanted.to_vec();
        wanted.sort();
        assert_eq!(actual, wanted);
    }
}

fn strict() -> tempfile::TempDir {
    let policy = r#"
[charter]
enforcement = "strict"

[whitelist]
enforcement = "strict"

[index]
enforcement = "strict"
active = [".github", "magic", "plumb", "simplex", "workshop"]
retired = ["actions"]
"#;
    overlay(&[(ATOM, policy)])
}

#[test]
fn governed() {
    let repo = Specimen::new();
    let strict = strict();
    repo.write("plumb.toml", "[identity]\nns = \"workshop\"\n");
    let charter = CHARTER.replace(
        "Source and help.",
        "See devices/, instances/, and skills/workshop/.",
    );
    repo.write("AGENTS.md", &charter);
    repo.write("devices/personal/README.md", "Device");
    repo.write("instances/personal/preview.md", "Preview");
    repo.write("skills/workshop/SKILL.md", "Skill");
    repo.expect(strict.path(), &[]);
    repo.write("notes/extra.md", "Uncited");
    repo.expect(strict.path(), &[(WHITELIST, WRONG)]);
    repo.write("devices/personal/AGENTS.md", "# Nested\n");
    repo.write("devices/personal/CLAUDE.md", "# Forbidden\n");
    repo.expect(
        strict.path(),
        &[(SKELETON, WRONG), (WHITELIST, WRONG), (WHITELIST, WRONG)],
    );
}

#[test]
fn budgets() {
    let repo = Specimen::new();
    let strict = strict();
    repo.write("plumb.toml", "[identity]\nns = \"workshop\"\n");
    let charter = CHARTER.replace("Source and help.", "See instances/ and skills/workshop/.");
    repo.write("AGENTS.md", &charter);
    for (path, limit) in [
        ("skills/workshop/SKILL.md", 4096),
        ("skills/workshop/references/bar.md", 12288),
        ("instances/node/references/setup.md", 12288),
    ] {
        let body = "é".repeat(limit / 2);
        repo.write(path, &body);
        repo.expect(strict.path(), &[]);
        repo.write(path, &(body + "x"));
        repo.expect(strict.path(), &[("document.skill-budget", WRONG)]);
        repo.write(path, "short");
    }
}
