use super::{Seat, manifest};
use crate::configuration::support;
use plumb::specs::{Claim, Seal, Session, pack};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const TOOL: &str = r#"#!/bin/sh
set -eu
case "$1" in
  --version) echo 'simplex v0.3.0' ;;
  build)
    test "$3" = '--verify'
    test ! -e "$2/break.sx"
    case "$2" in
      lemmas/left|lemmas/fork|lemmas/side|lemmas/join) expected=0.1.2 ;;
      *) expected=0.1.11 ;;
    esac
    grep -q "$expected" "$2/simplex.toml"
    grep -q "$expected" simplex.toml
    ;;
  specs)
    test "$2" = '.simplex/specs'
    test -f .simplex/specs/unit/probe.sx
    ;;
  *) exit 2 ;;
esac
"#;

fn parcel(root: &Path, name: &str, version: &str, dependencies: &[(&str, &str)]) {
    let source = b"fixture parcel";
    let digest = plumb::depot::sha(source);
    let mut seal = format!(
        "schema = 'simplex.seal/v1'\nscope = 'perish'\nname = '{name}'\nversion = '{version}'\nchannel = 'stable'\nsource = '{digest}'\napi = '{digest}'\nabi = '{digest}'\n"
    );
    for (dependency, version) in dependencies {
        seal.push_str(&format!("\n[[dependencies]]\nalias = '{dependency}'\nscope = 'perish'\nname = '{dependency}'\nversion = '{version}'\nchannel = 'stable'\nsource = '{digest}'\napi = '{digest}'\nabi = '{digest}'\n"));
    }
    let dir = root
        .join("store/perish")
        .join(name)
        .join(version)
        .join("stable");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("seal.toml"), seal).unwrap();
    std::fs::write(dir.join("source.tar"), source).unwrap();
}

impl Seat<'_> {
    fn checkout(&self, name: &str, dependencies: &[(&str, &str)]) {
        std::fs::create_dir_all(self.0).unwrap();
        self.git(&["init", "-q", "-b", "main"]);
        self.write(
            "simplex.toml",
            &format!("schema = 'simplex.workspace/v1'\nlemmas = ['{name}']\n"),
        );
        let mut source = manifest("").replace("parcel", name);
        source.push_str("\n[dependencies]\n");
        for (dependency, version) in dependencies {
            source.push_str(&format!("{dependency} = {{ scope = 'perish', name = '{dependency}', version = '{version}', channel = 'stable' }}\n"));
        }
        self.write(&format!("lemmas/{name}/simplex.toml"), &source);
        self.git(&["add", "."]);
    }

    fn specs(&self, home: &Path) {
        const ORIGIN: &str = "https://specs.right.perish.uk";
        let text = "[identity]\nns = 'right'\n[release.specs]\nversion = 'v0.1.0'\n";
        self.write("plumb.toml", text);
        self.git(&["add", "plumb.toml"]);
        let target = plumb::specs::declare(text).unwrap().unwrap();
        let files = BTreeMap::from([("unit/probe.sx".into(), b"probe\n".to_vec())]);
        let bundle = pack(&files).unwrap();
        let claim = Claim {
            ns: "right",
            generation: &bundle.digest,
            bundle: &bundle,
        };
        let seal = Seal::baseline(&claim, "v0.1.0", None, None)
            .unwrap()
            .encode()
            .unwrap();
        let object = format!("{ORIGIN}/v1/objects/{}", bundle.digest);
        let fetch = |url: &str| {
            Ok(match url {
                "https://specs.right.perish.uk/v1/right/baselines/v0.1.0.json" => {
                    Some(seal.clone())
                }
                _ if url == object => Some(bundle.bytes.clone()),
                _ => None,
            })
        };
        Session::new(ORIGIN, &home.join("cache/specs"), &fetch)
            .declared(&target, &[], false)
            .unwrap();
    }

    fn follow(&self, home: &Path, consumers: &[&Path], okay: bool) -> Value {
        let mut args = vec!["follow", "--verify", "perish/base/0.1.2/stable", "--json"];
        for path in consumers {
            args.extend(["--consumer", path.to_str().unwrap()]);
        }
        let output = self.run(home, &args, Some(home));
        assert_eq!(
            output.status.success(),
            okay,
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn consumers() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("home");
    std::fs::create_dir_all(home.join("tools")).unwrap();
    support::executable(&home.join("tools/simplex"), TOOL);
    let left = scratch.path().join("left");
    let right = scratch.path().join("right");
    let top = scratch.path().join("top");
    Seat(&left).checkout("left", &[("base", "0.1.0")]);
    Seat(&right).checkout("right", &[("left", "0.1.0"), ("base", "0.1.11")]);
    Seat(&top).checkout("top", &[("right", "0.1.0")]);
    Seat(&right).specs(&home);
    parcel(&home, "base", "0.1.2", &[]);
    parcel(&home, "base", "0.1.11", &[]);
    parcel(&home, "left", "0.1.0", &[("base", "0.1.0")]);
    parcel(
        &home,
        "right",
        "0.1.0",
        &[("left", "0.1.0"), ("base", "0.1.11")],
    );

    let report = Seat(&top).follow(&home, &[&right, &left], true);
    assert_eq!(report["schema"], "plumb.simplex-world/v2");
    let results = report["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    for (index, (name, version)) in [("left", "0.1.2"), ("right", "0.1.11"), ("top", "0.1.11")]
        .into_iter()
        .enumerate()
    {
        assert_eq!(results[index]["consumer"]["name"], name);
        assert_eq!(results[index]["depth"], index + 1);
        assert_eq!(results[index]["selected"]["version"], version);
    }
    assert!(!right.join(".simplex").exists());
    assert!(
        std::fs::read_to_string(left.join("lemmas/left/simplex.toml"))
            .unwrap()
            .contains("version = '0.1.0'")
    );

    let seat = Seat(&right);
    seat.write("lemmas/right/break.sx", "break\n");
    seat.git(&["add", "."]);
    let broken = Seat(&top).follow(&home, &[&left, &right], false);
    assert_eq!(broken["results"].as_array().unwrap().len(), 2);
    assert_eq!(broken["results"][1]["consumer"]["name"], "right");
    assert_eq!(broken["results"][1]["consumer"]["version"], "0.1.0");
    assert_eq!(broken["results"][1]["ok"], false);
    std::fs::remove_file(right.join("lemmas/right/break.sx")).unwrap();
    seat.git(&["add", "-u", "lemmas/right/break.sx"]);

    parcel(&home, "top", "0.1.0", &[("right", "0.1.0")]);
    parcel(&home, "end", "0.1.0", &[("top", "0.1.0")]);
    let end = scratch.path().join("end");
    Seat(&end).checkout("end", &[("top", "0.1.0")]);
    let tip = scratch.path().join("tip");
    Seat(&tip).checkout("tip", &[("end", "0.1.0")]);
    let deep = Seat(&tip).follow(&home, &[&end, &top, &left, &right], true);
    let results = deep["results"].as_array().unwrap();
    assert_eq!(results.len(), 5);
    for (index, name) in ["left", "right", "top", "end", "tip"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(results[index]["consumer"]["name"], name);
        assert_eq!(results[index]["depth"], index + 1);
    }

    let fork = scratch.path().join("fork");
    let side = scratch.path().join("side");
    let join = scratch.path().join("join");
    Seat(&fork).checkout("fork", &[("base", "0.1.0")]);
    Seat(&side).checkout("side", &[("base", "0.1.0")]);
    Seat(&join).checkout("join", &[("fork", "0.1.0"), ("side", "0.1.0")]);
    parcel(&home, "fork", "0.1.0", &[("base", "0.1.0")]);
    parcel(&home, "side", "0.1.0", &[("base", "0.1.0")]);
    let diamond = Seat(&join).follow(&home, &[&fork, &side], true);
    let results = diamond["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["consumer"]["name"], "fork");
    assert_eq!(results[0]["depth"], 1);
    assert_eq!(results[1]["consumer"]["name"], "side");
    assert_eq!(results[1]["depth"], 1);
    assert_eq!(results[2]["consumer"]["name"], "join");
    assert_eq!(results[2]["depth"], 2);

    let crowd = scratch.path().join("crowd");
    let names: Vec<_> = (0..256).map(|index| format!("n{index}")).collect();
    std::fs::create_dir_all(&crowd).unwrap();
    let seat = Seat(&crowd);
    seat.git(&["init", "-q", "-b", "main"]);
    let listed = names
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ");
    seat.write(
        "simplex.toml",
        &format!("schema = 'simplex.workspace/v1'\nlemmas = [{listed}]\n"),
    );
    for name in &names {
        let mut source = manifest("").replace("parcel", name);
        source.push_str(
            "\n[dependencies]\nbase = { scope = 'perish', name = 'base', version = '0.1.0', channel = 'stable' }\n",
        );
        seat.write(&format!("lemmas/{name}/simplex.toml"), &source);
    }
    seat.git(&["add", "."]);
    let excess = seat.follow(&home, &[], false);
    let error = excess["error"].as_str().unwrap();
    assert!(error.contains("node limit 256"), "{error}");
}
