use super::{Home, ORIGIN, Server, Writer, host, source};
use std::fs;
use std::process::Output;

struct Case {
    server: Server,
    root: tempfile::TempDir,
}

impl Case {
    fn open() -> Self {
        let server = Server::open();
        let root = tempfile::tempdir().unwrap();
        let text = format!(
            "[identity]\nns = 'plumb'\n[release.specs]\nsource = '{ORIGIN}'\nversion = 'v1.2.3'\n"
        );
        fs::write(root.path().join("plumb.toml"), text).unwrap();
        Self { server, root }
    }

    fn lodge(&self, issue: u64) -> String {
        let control = self.server.control();
        Writer::new(&control)
            .lodge("plumb", issue, &source(&format!("{issue}\n")), None)
            .unwrap()
            .generation
    }

    fn merge(&self, issue: u64, generation: &str, flags: &[&str]) -> Output {
        let args = [
            "specs",
            "merge",
            self.root.path().to_str().unwrap(),
            "--issue",
            &issue.to_string(),
            "--generation",
            generation,
        ];
        Home(self.root.path())
            .command(&self.server.endpoint, &args)
            .args(flags)
            .output()
            .unwrap()
    }

    fn fetch(&self, key: &str) -> Option<Vec<u8>> {
        self.server
            .routed(ORIGIN, &format!("{ORIGIN}/{key}"))
            .unwrap()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        self.server.stop();
    }
}

fn key(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn refusal(output: Output, detail: &str) {
    assert!(!output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(detail),
        "{output:?}"
    );
}

#[test]
fn contiguous() {
    let case = Case::open();
    let first = case.lodge(7);
    let second = case.lodge(42);
    let one = "v1/plumb/overlays/v1.2.3/1.json";
    let two = "v1/plumb/overlays/v1.2.3/2.json";
    let three = "v1/plumb/overlays/v1.2.3/3.json";
    refusal(
        case.merge(7, &first, &["--sequence", "2"]),
        "overlay 1 is missing",
    );
    assert_eq!(key(case.merge(7, &first, &[])), one);
    assert_eq!(key(case.merge(7, &first, &[])), one);
    assert!(case.fetch(two).is_none());
    assert_eq!(key(case.merge(42, &second, &[])), two);
    assert_eq!(key(case.merge(42, &second, &[])), two);
    assert_eq!(key(case.merge(7, &first, &[])), three);
    assert_eq!(
        key(case.merge(7, &first, &["--version", "v2.0.0", "--sequence", "1"])),
        "v1/plumb/overlays/v2.0.0/1.json",
    );
    refusal(case.merge(42, &second, &["--sequence", "1"]), "conflicts");
}

#[test]
fn conflict() {
    let case = Case::open();
    let generation = case.lodge(7);
    let one = "v1/plumb/overlays/v1.2.3/1.json";
    let two = "v1/plumb/overlays/v1.2.3/2.json";
    host::poke(case.server.address, "/race", one.as_bytes());
    refusal(case.merge(7, &generation, &[]), "conflicts");
    let body = case.fetch(one).unwrap();
    let held = plumb::specs::Seal::parse(&body).unwrap();
    assert_eq!(held.issue, Some(999));
    assert!(case.fetch(two).is_none());
    assert_eq!(key(case.merge(7, &generation, &[])), two);
    case.server.mutate(one);
    refusal(case.merge(7, &generation, &[]), "parse");
    assert!(case.fetch("v1/plumb/overlays/v1.2.3/3.json").is_none());
}
