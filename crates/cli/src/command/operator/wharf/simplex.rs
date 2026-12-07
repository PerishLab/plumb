use super::{git, text};
use crate::shape::workflow::coordinate::Coordinate;
use crate::shape::workflow::seal::Seal;
use crate::shape::workflow::simplex::{Evidence, lemmas};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) struct Stamp<'a> {
    pub root: &'a Path,
    pub remote: &'a str,
    pub listing: &'a str,
    pub version: &'a str,
    pub head: &'a str,
}

impl Stamp<'_> {
    pub(super) fn verify(&self) -> Result<(), String> {
        let base = self.version.split('-').next().unwrap_or(self.version);
        let branch = format!("refs/heads/{}", super::super::value::branch(base));
        let candidate = self.extract(&branch, self.head)?;
        let tree = Tree(candidate.path());
        let execution = tree.context()?;
        crate::command::guard::workflow::simplex::producer(&execution)?;
        let after = tree.seals(&execution)?;
        let Some(prior) = super::super::owed::below(self.listing, self.version) else {
            return Ok(());
        };
        let reference = format!("refs/tags/{}", prior.marker);
        let baseline = self.extract(&reference, &prior.commit)?;
        let old = Tree(baseline.path());
        let previous = old.context()?;
        let before = old.seals(&previous)?;
        Seal::evolution(&prior.marker, self.version, &before, &after)
    }

    fn extract(&self, reference: &str, commit: &str) -> Result<tempfile::TempDir, String> {
        let present = git(
            self.root,
            &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        )?;
        if !present.status.success() {
            text(
                "fetch simplex seal source",
                git(self.root, &["fetch", "--no-tags", self.remote, reference])?,
            )?;
        }
        let archived = git(self.root, &["archive", "--format=tar", commit])?;
        if !archived.status.success() {
            return Err(format!(
                "cannot archive {commit}: {}",
                String::from_utf8_lossy(&archived.stderr).trim()
            ));
        }
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        tar::Archive::new(archived.stdout.as_slice())
            .unpack(dir.path())
            .map_err(|error| format!("cannot unpack archived {commit}: {error}"))?;
        Ok(dir)
    }
}

struct Tree<'a>(&'a Path);

impl Tree<'_> {
    fn context(&self) -> Result<plumb::config::Execution, String> {
        let environment = crate::execution::environment("simplex")?;
        let mut execution =
            plumb::config::Execution::new(environment, &["simplex".into()], self.0)?;
        let home = execution.environment.simplex()?;
        let evidence = Evidence::read(self.0, &BTreeSet::new());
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
        Ok(execution)
    }

    fn seals(&self, execution: &plumb::config::Execution) -> Result<Vec<Seal>, String> {
        let paths = lemmas(self.0)?;
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let meta = self.graph(&paths)?;
        let chained = meta.values().any(|node| !node.deps.is_empty());
        if !chained {
            return direct(execution, &paths);
        }
        self.staged(execution, &meta)
    }

    fn graph(&self, paths: &[String]) -> Result<BTreeMap<String, Node>, String> {
        let mut held = BTreeMap::new();
        for seat in paths {
            let text = std::fs::read_to_string(self.0.join(seat).join("simplex.toml"))
                .map_err(|error| format!("cannot read {seat}/simplex.toml: {error}"))?;
            let doc = text
                .parse::<toml::Table>()
                .map_err(|error| format!("{seat}/simplex.toml does not parse: {error}"))?;
            let table = doc
                .get("lemma")
                .and_then(toml::Value::as_table)
                .ok_or_else(|| format!("{seat}/simplex.toml requires a [lemma] table"))?;
            let coordinate = Coordinate::parse(table, seat, "[lemma]")?;
            let deps = deps(&doc);
            held.insert(
                coordinate.name.clone(),
                Node {
                    seat: seat.clone(),
                    coordinate,
                    deps,
                },
            );
        }
        Ok(held)
    }

    fn staged(
        &self,
        execution: &plumb::config::Execution,
        nodes: &BTreeMap<String, Node>,
    ) -> Result<Vec<Seal>, String> {
        let home = tempfile::tempdir().map_err(|error| error.to_string())?;
        let store = home.path().join("store");
        std::fs::create_dir_all(&store).map_err(|error| error.to_string())?;
        if let Some(existing) = execution.environment.get("SIMPLEX_HOME") {
            mirror(&Path::new(existing).join("store"), &store)?;
        }
        let ordered = order(nodes)?;
        let home = home
            .path()
            .to_str()
            .ok_or("temporary SIMPLEX_HOME path is not UTF-8")?
            .to_string();
        let mut held = Vec::with_capacity(ordered.len());
        for name in ordered {
            let node = &nodes[&name];
            let output = execution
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
                    self.0.display()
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
            .output(&["simplex".into(), "seal".into(), seat.clone()])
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
        if let Some(node) = nodes.get(name) {
            for dep in &node.deps {
                if nodes.contains_key(dep) {
                    self.visit(dep, nodes)?;
                }
            }
        }
        self.visiting.remove(name);
        self.done.insert(name.to_string());
        self.out.push(name.to_string());
        Ok(())
    }
}

fn order(nodes: &BTreeMap<String, Node>) -> Result<Vec<String>, String> {
    let mut walk = Walk::default();
    for name in nodes.keys() {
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
