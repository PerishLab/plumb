mod check;
mod source;

use crate::shape::workflow::seal::Change;
use serde::Serialize;
use std::path::PathBuf;

pub(super) struct Input<'a> {
    pub remote: &'a str,
    pub candidate: Option<&'a str>,
    pub target: Option<&'a str>,
    pub from: Option<&'a str>,
    pub retire: &'a [String],
    pub overlay: &'a [PathBuf],
    pub audit: Option<&'a str>,
    pub json: bool,
}

#[derive(Default, Serialize)]
pub(super) struct Report {
    pub previous: Option<Point>,
    pub candidate: Option<String>,
    pub minimum: Option<String>,
    pub changes: Vec<Change>,
    pub specs: Option<Specs>,
    #[serde(rename = "needs_audit")]
    pub audit: bool,
    pub conflicts: Vec<String>,
    pub unknowns: Vec<String>,
}

#[derive(Clone, Serialize)]
pub(super) struct Point {
    pub marker: String,
    pub commit: String,
}

#[derive(Clone, Serialize)]
pub(super) struct Specs {
    pub from: Option<String>,
    pub retire: Vec<String>,
    pub overlays: usize,
    pub issues: Vec<u64>,
    pub audited: bool,
}

impl Input<'_> {
    pub(super) fn run(&self) -> i32 {
        let report = check::evaluate(self);
        let code = if report.conflicts.is_empty() && report.unknowns.is_empty() {
            0
        } else {
            1
        };
        if self.json {
            match serde_json::to_string_pretty(&report) {
                Ok(body) => {
                    println!("{body}");
                    code
                }
                Err(error) => {
                    eprintln!("plumb release preflight: cannot encode report: {error}");
                    1
                }
            }
        } else {
            println!("{}", render(&report));
            code
        }
    }
}

fn render(report: &Report) -> String {
    let mut lines = Vec::new();
    match &report.previous {
        Some(point) => lines.push(format!("previous: {} ({})", point.marker, point.commit)),
        None => lines.push("previous: none".into()),
    }
    match &report.candidate {
        Some(commit) => lines.push(format!("candidate: {commit}")),
        None => lines.push("candidate: unknown".into()),
    }
    match &report.minimum {
        Some(version) => lines.push(format!("minimum: {version}")),
        None => lines.push("minimum: unknown".into()),
    }
    for change in &report.changes {
        let mut kinds = Vec::new();
        if change.added {
            kinds.push("added");
        }
        if change.removed {
            kinds.push("removed");
        }
        if change.api.is_some() {
            kinds.push("api");
        }
        if change.abi.is_some() {
            kinds.push("abi");
        }
        lines.push(format!(
            "change: {}/{} {}",
            change.scope,
            change.name,
            kinds.join(",")
        ));
    }
    if report.audit {
        lines.push("needs_audit: true".into());
    }
    for conflict in &report.conflicts {
        lines.push(format!("conflict: {conflict}"));
    }
    for unknown in &report.unknowns {
        lines.push(format!("unknown: {unknown}"));
    }
    lines.join("\n")
}
