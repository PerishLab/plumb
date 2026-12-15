use crate::support::{CHARTER, home, overlay, plumb};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const ATOM: &str = "rules/atoms/document.toml";
const SKELETON: &str = "document.charter-skeleton";
const LIMIT: &str = "document.charter-budget";
const SKILL: &str = "document.skill-budget";
const WHITELIST: &str = "document.unstructured-whitelist";
const INDEXED: &str = "document.bailiwick-indexed";
const WRONG: &str = "out of true";
const NOTED: &str = "noted";

struct Repository(tempfile::TempDir);

impl Repository {
    fn new() -> Self {
        Self(crate::fixture())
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

    fn report(&self, home: &Path) -> (bool, Value) {
        let output = plumb()
            .args(["doctor", "--json"])
            .arg(self.0.path())
            .env("PLUMB_HOME", home)
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{error}: {}", String::from_utf8_lossy(&output.stderr)));
        (output.status.success(), report)
    }

    fn findings(&self, home: &Path) -> Vec<(String, String)> {
        let (_, report) = self.report(home);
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

fn transitional() -> tempfile::TempDir {
    let policy = r#"
[charter]
enforcement = "transitional"

[whitelist]
enforcement = "transitional"

[index]
enforcement = "transitional"
active = [".github", "magic", "plumb", "simplex"]
retired = ["actions"]
"#;
    overlay(&[(ATOM, policy)])
}

mod budget;
mod index;

#[test]
fn valid() {
    let repo = Repository::new();
    let transitional = transitional();
    let strict = home();
    repo.write("plumb.toml", "[identity]\nns = \"plumb\"\n");
    repo.expect(transitional.path(), &[]);
    repo.expect(strict.path(), &[]);
}

#[test]
fn malformed() {
    let repo = Repository::new();
    let transitional = transitional();
    let strict = home();
    repo.write("plumb.toml", "[identity]\nns = \"plumb\"\n");
    for charter in [
        CHARTER.replace("## Exit", "### Exit"),
        CHARTER
            .replace("## Exit", "## Question")
            .replacen("## Question", "## Exit", 1),
        format!("{CHARTER}\n## Extra\n\nBody\n"),
        CHARTER.replace("Exit body.", ""),
        CHARTER.replace("# Specimen", "#"),
        CHARTER.replace("Exit body.", "# Extra"),
    ] {
        repo.write("AGENTS.md", &charter);
        repo.expect(transitional.path(), &[(SKELETON, NOTED)]);
        repo.expect(strict.path(), &[(SKELETON, WRONG)]);
    }
}

#[test]
fn missing() {
    let repo = Repository::new();
    let home = home();
    repo.git(&["rm", "-f", "AGENTS.md"]);
    repo.expect(home.path(), &[(SKELETON, WRONG)]);
}

#[test]
fn forbidden() {
    let repo = Repository::new();
    let home = home();
    for path in ["crates/foo/AGENTS.md", "ARCHITECTURE.md", "docs/CLAUDE.md"] {
        repo.write(path, "# Forbidden\n");
    }
    repo.expect(
        home.path(),
        &[(SKELETON, WRONG), (WHITELIST, WRONG), (WHITELIST, WRONG)],
    );
}

#[test]
fn design() {
    let repo = Repository::new();
    let transitional = transitional();
    let strict = home();
    repo.write("plumb.toml", "[identity]\nns = \"plumb\"\n");
    repo.write("README.md", "# Readme\n");
    repo.write("CREDITS.md", "# Credits\n");
    repo.expect(strict.path(), &[]);
    repo.write("DESIGN.md", "# Design\n");
    for reference in [
        "Source and help.",
        "OLD-DESIGN.md",
        "docs/DESIGN.md",
        "```\nDESIGN.md\n```",
    ] {
        repo.write("AGENTS.md", &CHARTER.replace("Source and help.", reference));
        repo.expect(transitional.path(), &[(WHITELIST, WRONG)]);
    }
    repo.write(
        "AGENTS.md",
        &CHARTER.replace("## Authorities", "### Authorities"),
    );
    repo.expect(
        transitional.path(),
        &[(SKELETON, NOTED), (WHITELIST, NOTED)],
    );
    repo.expect(strict.path(), &[(SKELETON, WRONG), (WHITELIST, WRONG)]);
    repo.write(
        "AGENTS.md",
        &CHARTER.replace("Source and help.", "[Design](./DESIGN.md)"),
    );
    repo.write("DESIGN.md", "# Design\n\n~~~\n## Roadmap\n~~~\n");
    repo.expect(strict.path(), &[]);
    for heading in ["Roadmap", "Question", "Responsibility", "Non-goals", "Exit"] {
        repo.write("DESIGN.md", &format!("# Design\n\n## {heading}\n"));
        repo.expect(transitional.path(), &[(WHITELIST, WRONG)]);
    }
}

#[test]
fn manuals() {
    let repo = Repository::new();
    let strict = home();
    repo.write("plumb.toml", "[identity]\nns = \"magic\"\n");
    let charter = CHARTER.replace(
        "Source and help.",
        "See `proof/shift.md` and `round.MARKDOWN`.",
    );
    repo.write("AGENTS.md", &charter);
    repo.write("proof/shift.md", "Proof");
    repo.write("proof/round.MARKDOWN", "Proof");
    repo.expect(strict.path(), &[]);
    repo.write("proof/extra.md", "Uncited");
    repo.expect(strict.path(), &[(WHITELIST, WRONG)]);
}

#[test]
fn stray() {
    let repo = Repository::new();
    let transitional = transitional();
    let strict = home();
    repo.write("plumb.toml", "[identity]\nns = \"plumb\"\n");
    repo.write("docs/guide.md", "# Guide\n");
    repo.write("other.MARKDOWN", "# Other\n");
    std::fs::write(repo.0.path().join("CLAUDE.md"), "# Untracked\n").unwrap();
    repo.expect(
        transitional.path(),
        &[(WHITELIST, NOTED), (WHITELIST, NOTED)],
    );
    repo.expect(strict.path(), &[(WHITELIST, WRONG), (WHITELIST, WRONG)]);
}

#[test]
fn cookbook() {
    for rule in [SKELETON, LIMIT, SKILL, WHITELIST, INDEXED] {
        let output = plumb().args(["cookbook", rule]).output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains(rule));
    }
}
