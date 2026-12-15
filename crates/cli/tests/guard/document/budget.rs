use super::{ATOM, CHARTER, LIMIT, NOTED, Repository, SKILL, WRONG, home, plumb, transitional};
use std::path::Path;

fn sized(bytes: usize, lines: usize) -> String {
    let head = format!(
        "{CHARTER}{}",
        "\n".repeat(lines - CHARTER.lines().count() - 1)
    );
    let tail = "x".repeat(bytes - head.len());
    head + &tail
}

fn evidence(repo: &Repository, home: &Path, code: &str, grade: &str) -> String {
    let (success, report) = repo.report(home);
    let findings = &report["findings"];
    assert_eq!(success, grade == NOTED, "{findings}");
    let finding = findings
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["code"] == code)
        .unwrap_or_else(|| panic!("{findings}"));
    assert_eq!(finding["grade"], grade);
    let evidence = finding["evidence"].as_str().unwrap();
    assert!(evidence.contains(&format!("see: plumb cookbook {code}")));
    evidence.to_owned()
}

#[test]
fn ratchet() {
    let repo = Repository::new();
    let home = home();
    let manifest = std::fs::read_to_string(repo.0.path().join("plumb.toml")).unwrap();
    repo.write("plumb.toml", &manifest.replace("plumb", "codehull"));
    repo.write("AGENTS.md", &sized(8192, 100));
    repo.expect(home.path(), &[]);
    for (bytes, lines, grade) in [
        (15826, 106, NOTED),
        (15827, 106, WRONG),
        (15826, 107, WRONG),
    ] {
        repo.write("AGENTS.md", &sized(bytes, lines));
        let message = evidence(&repo, home.path(), LIMIT, grade);
        assert!(message.contains(&format!("{bytes} B / {lines} lines")));
        assert!(message.contains("target 8192 B / 100 lines"));
        assert!(message.contains("ratchet ceiling 15826 B / 106 lines"));
    }
}

#[test]
fn defaults() {
    let repo = Repository::new();
    let home = transitional();
    repo.write("AGENTS.md", &sized(8192, 100));
    repo.expect(home.path(), &[]);
    for (bytes, lines) in [(8193, 100), (8192, 101)] {
        repo.write("AGENTS.md", &sized(bytes, lines));
        evidence(&repo, home.path(), LIMIT, WRONG);
    }
    let output = plumb()
        .arg("doctor")
        .arg(repo.0.path())
        .env("PLUMB_HOME", home.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let human = String::from_utf8(output.stdout).unwrap();
    assert!(human.contains("see: plumb cookbook document.charter-budget"));
}

#[test]
fn skills() {
    let repo = Repository::new();
    let home = transitional();
    for (path, limit) in [
        ("skills/foo/SKILL.md", 4096),
        ("skills/foo/references/bar.md", 12288),
        ("instances/a/b/references/bar.md", 12288),
    ] {
        repo.write(path, &"x".repeat(limit));
        repo.expect(home.path(), &[(super::WHITELIST, NOTED)]);
        repo.write(path, &"x".repeat(limit + 1));
        let message = evidence(&repo, home.path(), SKILL, WRONG);
        assert!(message.contains(path));
        assert!(message.contains(&format!("{} B, limit {limit} B", limit + 1)));
        repo.git(&["rm", "-q", "-f", path]);
    }
}

#[test]
fn malformed() {
    let repo = Repository::new();
    let home = transitional();
    let path = home.path().join("overlay").join(ATOM);
    let policy = std::fs::read_to_string(&path).unwrap();
    for value in ["42", "{ bytes = 0, lines = 1 }", "{ bytes = 1, lines = 0 }"] {
        let body = format!("{policy}\n[charter_budget.ratchet]\nplumb = {value}\n");
        std::fs::write(&path, body).unwrap();
        let (ok, report) = repo.report(home.path());
        assert!(!ok);
        assert!(report["findings"].as_array().unwrap().iter().any(|item| {
            item["grade"] == "blind" && item["evidence"].as_str().unwrap().contains(ATOM)
        }));
    }
}
