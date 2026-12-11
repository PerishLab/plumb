mod plan;
mod verify;

use crate::shape::workflow::coordinate::Coordinate;
use crate::shape::workflow::simplex::graph;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    upstream: String,
    ok: bool,
    results: Vec<Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct Verdict {
    consumer: Coordinate,
    root: PathBuf,
    tree: String,
    depth: usize,
    requires: Vec<Coordinate>,
    selected: Coordinate,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub(crate) fn run(input: super::Input, upstream: &str, consumers: Vec<PathBuf>) -> i32 {
    let mut report = Report {
        schema: graph::SCHEMA,
        upstream: upstream.into(),
        ok: true,
        results: Vec::new(),
        error: None,
    };
    let planned = coordinate(upstream).and_then(|candidate| {
        plan::Plan::read(std::iter::once(input.root).chain(consumers), &candidate)
    });
    match planned {
        Ok(plan) => {
            for check in &plan.checks {
                let root = &plan.roots[check.root];
                let (selected, error) = match verify::run(root, check) {
                    Ok(selected) => (selected, None),
                    Err(error) => (
                        check
                            .selected
                            .clone()
                            .unwrap_or_else(|_| check.proposal.clone()),
                        Some(error),
                    ),
                };
                report.ok = error.is_none();
                report.results.push(Verdict {
                    consumer: check.consumer.clone(),
                    root: root.path.clone(),
                    tree: root.tree.clone(),
                    depth: check.depth,
                    requires: check.requires.clone(),
                    selected,
                    ok: report.ok,
                    error,
                });
                if !report.ok {
                    break;
                }
            }
        }
        Err(error) => {
            report.ok = false;
            report.error = Some(error);
        }
    }
    if input.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).expect("Simplex report")
        );
    } else {
        println!("plumb follow --verify {upstream}");
        for checked in &report.results {
            println!(
                "{} {} at depth {}, using {}",
                if checked.ok { "pass" } else { "fail" },
                checked.consumer.display(),
                checked.depth,
                checked.selected.display()
            );
            if let Some(error) = &checked.error {
                eprintln!("{error}");
            }
        }
        if let Some(error) = &report.error {
            eprintln!("{error}");
        }
    }
    i32::from(!report.ok)
}

fn coordinate(raw: &str) -> Result<Coordinate, String> {
    let parts = raw.split('/').collect::<Vec<_>>();
    let [scope, name, version, channel] = parts.as_slice() else {
        return Err("--verify requires SCOPE/NAME/VERSION/CHANNEL".into());
    };
    let held = Coordinate {
        scope: (*scope).into(),
        name: (*name).into(),
        version: (*version).into(),
        channel: (*channel).into(),
    };
    held.validate("follow --verify", "coordinate")?;
    Ok(held)
}
