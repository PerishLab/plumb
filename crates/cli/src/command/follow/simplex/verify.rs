use super::plan::{Check, Root};
use crate::command::guard::precommit::tree::Index;
use crate::command::guard::workflow::simplex::{self, Guard};
use crate::command::guard::workflow::tree::Tree;
use crate::shape::workflow::coordinate::Coordinate;
use crate::shape::workflow::seal::Seal;
use std::path::Path;
use toml_edit::{DocumentMut, InlineTable, Item, Value};

pub(super) fn run(root: &Root, check: &Check) -> Result<Coordinate, String> {
    let proposed = check.selected.as_ref().map_err(Clone::clone)?;
    let index = Index::new(&root.path, &root.tree)?;
    let environment = crate::execution::environment("simplex")?;
    let mut execution =
        plumb::config::Execution::new(environment, &["simplex".into()], &index.root)?;
    let home = execution.environment.simplex()?;
    simplex::producer(&execution)?;

    let tree = Tree::read(&index.root, None)?;
    let evidence = tree.simplex()?;
    let mut dependencies = vec![proposed.clone()];
    dependencies.extend(evidence.external.into_iter().map(|held| held.coordinate));
    let resolved = Seal::world(&home, &dependencies)?;
    let selected = resolved
        .into_iter()
        .map(|seal| seal.coordinate)
        .find(|coordinate| coordinate.key() == proposed.key())
        .ok_or("resolved Simplex world is missing the proposed dependency")?;

    let specs = root
        .manifest
        .as_deref()
        .map(|text| simplex::hydrate(text, &home, &plumb::bucket::secure))
        .transpose()?
        .flatten();
    let _stage = Guard::enter(&index.root, specs.as_ref().map(|held| &held.files))?;
    patch(&index.root.join(&check.seat), &selected)?;
    patch(&index.root.join("simplex.toml"), &selected)?;
    let lemma = check
        .seat
        .strip_suffix("/simplex.toml")
        .ok_or("invalid Lemma seat")?;
    command(
        &index.root,
        &execution,
        &["simplex", "build", lemma, "--verify"],
    )?;
    if specs.is_some_and(|held| !held.files.is_empty()) {
        command(
            &index.root,
            &execution,
            &["simplex", "specs", ".simplex/specs"],
        )?;
    }
    Ok(selected)
}

fn patch(path: &Path, selected: &Coordinate) -> Result<(), String> {
    let failed = |error| format!("{}: {error}", path.display());
    if !std::fs::symlink_metadata(path).map_err(failed)?.is_file() {
        return Err(format!("{} must be a regular manifest", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(failed)?;
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let dependencies = doc
        .entry("dependencies")
        .or_insert(Item::Table(toml_edit::Table::new()));
    let table = dependencies
        .as_table_like_mut()
        .ok_or("Simplex dependencies must be a table")?;
    let mut found = false;
    for (_, item) in table.iter_mut() {
        if let Some(entry) = item.as_table_like_mut()
            && entry.get("scope").and_then(Item::as_str) == Some(&selected.scope)
            && entry.get("name").and_then(Item::as_str) == Some(&selected.name)
        {
            entry.insert("version", toml_edit::value(&selected.version));
            found = true;
        }
    }
    if !found {
        let mut alias = "plumbverify".to_string();
        while table.contains_key(&alias) {
            alias.push('x');
        }
        let mut entry = InlineTable::new();
        for (key, value) in [
            ("scope", &selected.scope),
            ("name", &selected.name),
            ("version", &selected.version),
            ("channel", &selected.channel),
        ] {
            entry.insert(key, Value::from(value));
        }
        table.insert(&alias, Item::Value(Value::InlineTable(entry)));
    }
    std::fs::write(path, doc.to_string()).map_err(failed)
}

fn command(root: &Path, execution: &plumb::config::Execution, args: &[&str]) -> Result<(), String> {
    let argv = args
        .iter()
        .map(|arg| (*arg).to_string())
        .collect::<Vec<_>>();
    crate::execution::process::run(root, &argv, Some(execution))
}
