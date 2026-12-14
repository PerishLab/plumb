use super::Summary;
use crate::judge::{finding, show};
use crate::shape;
use std::path::Path;

pub struct Held<'a> {
    pub root: &'a Path,
    pub shape: &'a shape::Shape,
    pub vocabulary: &'a Result<plumb::vocabulary::Report, plumb::vocabulary::Refusal>,
    pub findings: &'a [finding::Finding],
    pub briefs: &'a [String],
}

pub fn render(seen: Held<'_>) {
    let Held {
        root,
        shape: held,
        vocabulary,
        findings,
        briefs,
    } = seen;
    let summary = Summary::new(findings, &held.dependencies);
    println!("plumb doctor {}", root.display());
    println!();
    println!("  wrappers  {}", show(&held.wrappers));
    println!("  layout    {}", show(&held.dirs));
    println!("  lanes     {}", show(&held.lanes));
    println!("  publishes {}", show(&held.ships));
    if !held.release.executables.is_empty() {
        println!("  binaries  {}", held.release.executables.join(", "));
    }
    if !held.release.placements.is_empty() {
        println!("  places    {}", held.release.placements.join(", "));
    }
    if !held.release.libraries.is_empty() {
        println!("  libraries {}", held.release.libraries.join(" "));
    }
    if !held.sites.is_empty() {
        println!("  sites     {}", show(&held.sites));
    }
    for dependency in &held.dependencies.held {
        println!(
            "  deps      {} {} {} -> {} (latest {}) [{}]",
            dependency.ecosystem.name(),
            dependency.name,
            dependency.requirement,
            dependency.resolution,
            dependency.latest.as_deref().unwrap_or("unknown"),
            dependency.seat,
        );
    }
    if !held.topology.nodes.is_empty() || !held.topology.unknown.is_empty() {
        println!(
            "  topology  {} nodes, {} edges, {} architectural cycles, {} unknown (root {:?})",
            held.topology.nodes.len(),
            held.topology.edges.len(),
            held.topology.cycles.len(),
            held.topology.unknown.len(),
            held.topology.root,
        );
    }
    if held.topology.ecosystem.is_some() {
        println!("  root      cargo closure");
    }
    match (held.block, held.path) {
        (Some(block), Some(path)) => println!(
            "  law       block={block} path={path} grants={}",
            show(&held.grants)
        ),
        _ => println!("  law       undeclared"),
    }
    match vocabulary {
        Ok(report) => println!(
            "  vocabulary {} {} retired={} scanned={}/{}",
            report.codec,
            &report.digest[..12],
            report.retired,
            report.coverage.scanned,
            report.coverage.tracked
        ),
        Err(error) => println!("  vocabulary blind: {error}"),
    }
    for brief in briefs {
        println!("  brief     {brief}");
    }
    println!();
    if findings.is_empty() && summary.lagging == 0 {
        println!("  true to the skeleton");
        return;
    }
    if !findings.is_empty() {
        for finding in findings {
            println!(
                "  {}: {} [{}]",
                finding.grade, finding.evidence, finding.scope
            );
        }
        println!();
    }
    let mut line = format!(
        "  {} out of true, {} unknown to the skeleton, {} blind, {} noted",
        summary.wrong, summary.unknown, summary.blind, summary.noted
    );
    if summary.lagging > 0 {
        line.push_str(&format!(", {} lagging first-party", summary.lagging));
    }
    println!("{line}");
}
