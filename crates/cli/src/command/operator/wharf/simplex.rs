use crate::shape::workflow::coordinate::Coordinate;
use crate::shape::workflow::seal::Seal;
use crate::shape::workflow::simplex::{Evidence, LEMMA, lemmas};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(in crate::command) struct Tree<'a>(pub(in crate::command) &'a Path);

impl Tree<'_> {
    fn context(
        &self,
        paths: &[String],
    ) -> Result<(plumb::config::Execution, tempfile::TempDir), String> {
        let environment = crate::execution::environment("simplex")?;
        let mut execution =
            plumb::config::Execution::new(environment, &["simplex".into()], self.0)?;
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let store = temp.path().join("store");
        std::fs::create_dir_all(&store).map_err(|error| error.to_string())?;
        if let Some(existing) = execution.environment.home() {
            mirror(&existing.join("store"), &store)?;
        }
        let home = execution.environment.relocate(temp.path())?;
        let evidence = Evidence::selected(self.0, paths);
        if let Some(error) = evidence.unread.first().or_else(|| evidence.invalid.first()) {
            return Err(error.clone());
        }
        let coords = evidence
            .external
            .into_iter()
            .map(|item| item.coordinate)
            .collect::<Vec<_>>();
        Seal::hydrate(&home, &coords)?;
        Seal::verify(&home, &coords)?;
        crate::command::guard::workflow::simplex::producer(&execution)?;
        Ok((execution, temp))
    }

    pub(in crate::command) fn seals(&self, paths: &[String]) -> Result<Vec<Seal>, String> {
        let published = self.graph(paths)?;
        if published.values().all(|node| node.deps.is_empty()) {
            let (execution, _home) = self.context(paths)?;
            return direct(&execution, paths);
        }
        let nodes = self.graph(&lemmas(self.0)?)?;
        let ordered = order(&published, &nodes)?;
        let closure = ordered
            .iter()
            .map(|name| nodes[name].seat.clone())
            .collect::<Vec<_>>();
        let (execution, home) = self.context(&closure)?;
        Stage {
            root: self.0,
            execution: &execution,
            home: home.path(),
            nodes: &nodes,
            published: &published,
        }
        .run(ordered)
    }

    fn graph(&self, paths: &[String]) -> Result<BTreeMap<String, Node>, String> {
        let mut held = BTreeMap::new();
        for seat in paths {
            let text = std::fs::read_to_string(self.0.join(seat).join("simplex.toml"))
                .map_err(|error| format!("cannot read {seat}/simplex.toml: {error}"))?;
            let doc = text
                .parse::<toml::Table>()
                .map_err(|error| format!("{seat}/simplex.toml does not parse: {error}"))?;
            if doc.get("schema").and_then(toml::Value::as_str) != Some(LEMMA) {
                return Err(format!(
                    "{seat}/simplex.toml must declare schema = {LEMMA:?}"
                ));
            }
            let table = doc
                .get("lemma")
                .and_then(toml::Value::as_table)
                .ok_or_else(|| format!("{seat}/simplex.toml requires a [lemma] table"))?;
            let coordinate = Coordinate::parse(table, seat, "[lemma]")?;
            let deps = deps(&doc);
            let previous = held.insert(
                coordinate.name.clone(),
                Node {
                    seat: seat.clone(),
                    coordinate,
                    deps,
                },
            );
            if previous.is_some() {
                return Err(format!("duplicate workspace lemma name in {seat}"));
            }
        }
        Ok(held)
    }
}

struct Stage<'a> {
    root: &'a Path,
    execution: &'a plumb::config::Execution,
    home: &'a Path,
    nodes: &'a BTreeMap<String, Node>,
    published: &'a BTreeMap<String, Node>,
}

impl Stage<'_> {
    fn run(&self, ordered: Vec<String>) -> Result<Vec<Seal>, String> {
        let store = self.home.join("store");
        let home = self
            .home
            .to_str()
            .ok_or("temporary SIMPLEX_HOME path is not UTF-8")?
            .to_string();
        let mut held = Vec::with_capacity(self.published.len());
        for name in ordered {
            let node = &self.nodes[&name];
            let output = self
                .execution
                .output(&[
                    "simplex".into(),
                    "publish".into(),
                    node.seat.clone(),
                    "--home".into(),
                    home.clone(),
                ])
                .map_err(|error| format!("cannot run simplex publish {}: {error}", node.seat))?;
            if !output.status.success() {
                return Err(format!(
                    "simplex publish {} failed: {}",
                    node.seat,
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
            if !self.published.contains_key(&name) {
                continue;
            }
            let path = store
                .join(&node.coordinate.scope)
                .join(&node.coordinate.name)
                .join(&node.coordinate.version)
                .join(&node.coordinate.channel)
                .join("seal.toml");
            let body = std::fs::read_to_string(&path).map_err(|error| {
                format!(
                    "cannot read {} in {}: {error}",
                    path.display(),
                    self.root.display()
                )
            })?;
            held.push(Seal::parse(&body, &node.seat)?);
        }
        held.sort();
        Ok(held)
    }
}

fn direct(execution: &plumb::config::Execution, paths: &[String]) -> Result<Vec<Seal>, String> {
    let mut held = Vec::with_capacity(paths.len());
    for seat in paths {
        let output = execution
            .seal(seat)
            .map_err(|error| format!("cannot run simplex seal {seat}: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "simplex seal {seat} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let body = std::str::from_utf8(&output.stdout)
            .map_err(|_| format!("simplex seal {seat} stdout is not UTF-8"))?;
        held.push(Seal::parse(body, seat)?);
    }
    held.sort();
    Ok(held)
}

struct Node {
    seat: String,
    coordinate: Coordinate,
    deps: Vec<String>,
}

fn deps(doc: &toml::Table) -> Vec<String> {
    let Some(table) = doc.get("dependencies").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (alias, item) in table {
        if let Some(value) = item
            .as_table()
            .and_then(|entry| entry.get("workspace"))
            .and_then(toml::Value::as_str)
        {
            found.push(if value == "*" {
                alias.clone()
            } else {
                value.to_string()
            });
        }
    }
    found
}

#[derive(Default)]
struct Walk {
    visiting: BTreeSet<String>,
    done: BTreeSet<String>,
    out: Vec<String>,
}

impl Walk {
    fn visit(&mut self, name: &str, nodes: &BTreeMap<String, Node>) -> Result<(), String> {
        if self.done.contains(name) {
            return Ok(());
        }
        if !self.visiting.insert(name.to_string()) {
            return Err(format!("cyclic workspace lemma dependency at {name}"));
        }
        let node = nodes
            .get(name)
            .ok_or_else(|| format!("missing workspace lemma {name}"))?;
        for dep in &node.deps {
            self.visit(dep, nodes)?;
        }
        self.visiting.remove(name);
        self.done.insert(name.to_string());
        self.out.push(name.to_string());
        Ok(())
    }
}

fn order(
    published: &BTreeMap<String, Node>,
    nodes: &BTreeMap<String, Node>,
) -> Result<Vec<String>, String> {
    let mut walk = Walk::default();
    for name in published.keys() {
        walk.visit(name, nodes)?;
    }
    Ok(walk.out)
}

fn mirror(source: &Path, target: &Path) -> Result<(), String> {
    if !source.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let dest = target.join(entry.file_name());
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|error| error.to_string())?;
            mirror(&entry.path(), &dest)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), dest).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
#[test]
fn capacity() {
    use plumb::config::{Contract, Execution};
    let root = tempfile::tempdir().unwrap();
    let tool = root.path().join("simplex");
    plumb::testing::executable(
        &tool,
        "#!/bin/sh\n[ \"$1\" = seal ] || exit 1\nexec /bin/cat \"$2\"\n",
    );
    let environment = Contract {
        inherit: vec!["PATH".into()],
        managed: vec![],
        reject: vec![],
        bind: Default::default(),
    }
    .capture([("PATH".into(), root.path().as_os_str().to_owned())])
    .unwrap();
    let execution = Execution::new(environment, &["simplex".into()], root.path()).unwrap();
    let digest = "a".repeat(64);
    let mut doc = format!(
        "schema = 'simplex.seal/v1'\nscope = 'perish'\nname = 'parcel'\nversion = '0.1.0'\nchannel = 'stable'\nsource = '{digest}'\napi = '{digest}'\nabi = '{digest}'\n#"
    );
    let paths = ["parcel".to_string()];
    let path = root.path().join("parcel");
    doc.push_str(&"a".repeat(1024 * 1024 - doc.len()));
    std::fs::write(&path, &doc).unwrap();
    let seals = direct(&execution, &paths).unwrap();
    assert_eq!(seals[0].api, digest);
    let ordinary = execution
        .output(&["simplex".into(), "seal".into(), paths[0].clone()])
        .unwrap_err();
    assert!(ordinary.contains("65536"), "{ordinary}");
    doc.push('b');
    std::fs::write(&path, doc).unwrap();
    let error = direct(&execution, &paths).unwrap_err();
    assert!(error.contains("1048576"), "{error}");
}
