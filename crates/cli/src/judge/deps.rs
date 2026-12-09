use super::finding::{Found, Seed, blind, wrong};
use crate::catalog::rules::deps as rule;
use crate::catalog::rules::release::DATUM_RECORDED;
use crate::catalog::set;
use crate::shape::{self, Dependency};
use plumb_cli::Verdict;

pub fn check(held: &shape::Shape) -> Found {
    let mut found = Found::new();
    topology(&held.topology, &mut found);
    if held.binary && !held.clap {
        found.push(wrong(
            &rule::RUST_BINARY_USES_CLAP,
            "ships a rust binary without clap",
        ));
    }
    if held.binary && !held.substrate {
        found.push(wrong(
            &rule::RUST_BINARY_USES_PLUMB,
            "ships a rust binary without plumb",
        ));
    }
    if let Some(version) = &held.dependencies.missing {
        found.push(wrong(
            &DATUM_RECORDED,
            format!("release line {version} records no datum to judge against"),
        ));
    }
    for error in &held.dependencies.blind {
        found.push(blind(&rule::FIRST_PARTY_STABLE_LATEST, error.clone()));
    }
    for pinned in &held.dependencies.pinned {
        found.push(wrong(&rule::SELF_BUILT_DEPENDENCY_UNPINNED, pinned.clone()));
    }
    for error in &held.dependencies.illegible {
        found.push(blind(&rule::SELF_BUILT_DEPENDENCY_UNPINNED, error.clone()));
    }
    for dependency in &held.dependencies.held {
        currency(dependency, held.dependencies.locked, &mut found);
    }
    loaders(&held.dependencies, &mut found);
    simplex(held, &mut found);
    for (seat, name) in &held.node {
        if set::current().blacklist.contains(name) {
            found.push(wrong(
                &rule::STYLING_PACKAGE_ALLOWED,
                format!("{seat} depends on blacklisted styling package {name}"),
            ));
        }
    }
    found
}

fn topology(report: &shape::topology::Report, found: &mut Found) {
    if report.root == Some(false) {
        return;
    }
    for refusal in &report.refusals {
        let path = refusal
            .path
            .iter()
            .map(|edge| {
                format!(
                    "{} -> {} ({}, {:?})",
                    edge.from, edge.to, edge.kind, edge.target
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        found.push(wrong(
            &rule::ROOT_LIBRARY_CLOSED,
            format!("{}: {path}", refusal.reason),
        ));
    }
    for unknown in &report.unknown {
        found.push(blind(&rule::ROOT_LIBRARY_CLOSED, unknown));
    }
}

fn loaders(held: &shape::Dependencies, found: &mut Found) {
    for (seat, name) in &held.direct {
        if set::current().refused.contains(name) {
            found.push(wrong(
                &rule::LOADER_ABSENT,
                format!(
                    "{seat} depends on .env loader {name}; declare settings through Radicula Cascade and explicit application inputs"
                ),
            ));
        }
    }
    for error in &held.unread {
        found.push(blind(&rule::LOADER_ABSENT, error.clone()));
    }
}

fn simplex(shape: &shape::Shape, found: &mut Found) {
    let held = &shape.dependencies.simplex;
    if !held.active {
        return;
    }
    if let shape::layout::Held::Stated(layout) = &shape.layout.held {
        for seat in &layout.seats {
            if seat.head() == "tools" {
                found.push(wrong(
                    &rule::SIMPLEX_CHANNEL_ADMITTED,
                    format!("simplex workspace forbids layout seat {}", seat.path),
                ));
            }
        }
    }
    let policy = &set::current().simplex;
    for path in &held.locks {
        found.push(wrong(
            &rule::SIMPLEX_CHANNEL_ADMITTED,
            format!("simplex workspace forbids lockfile {path}"),
        ));
    }
    for error in &held.invalid {
        found.push(wrong(&rule::SIMPLEX_CHANNEL_ADMITTED, error.clone()));
    }
    for error in &held.unread {
        found.push(blind(&rule::SIMPLEX_CHANNEL_ADMITTED, error.clone()));
    }
    for lemma in &held.lemmas {
        if !policy.scopes.contains(&lemma.coordinate.scope) {
            found.push(wrong(
                &rule::SIMPLEX_CHANNEL_ADMITTED,
                format!(
                    "{} [lemma] scope {} is outside controlled scopes",
                    lemma.seat, lemma.coordinate.scope
                ),
            ));
        }
    }
    for item in &held.external {
        if !policy.scopes.contains(&item.coordinate.scope) {
            found.push(wrong(
                &rule::SIMPLEX_CHANNEL_ADMITTED,
                format!(
                    "{} dependency {} scope {} is outside controlled scopes",
                    item.seat, item.alias, item.coordinate.scope
                ),
            ));
        }
        if item.coordinate.channel != policy.channel {
            found.push(wrong(
                &rule::SIMPLEX_CHANNEL_ADMITTED,
                format!(
                    "{} dependency {} uses channel {}, expected {}",
                    item.seat, item.alias, item.coordinate.channel, policy.channel
                ),
            ));
        }
    }
}

const SUBSTRATE: [&str; 2] = ["plumb", "@perishlab/plumb"];

fn currency(dependency: &Dependency, locked: bool, found: &mut Found) {
    if let Some((_, current)) = set::current()
        .retired
        .iter()
        .find(|(name, _)| name == &dependency.name)
    {
        found.push(wrong(
            &rule::CURRENT_DEPENDENCY_NAME,
            format!("depends on {}, renamed to {current}", dependency.name),
        ));
        return;
    }
    for verdict in plumb_cli::judge(dependency) {
        match verdict {
            Verdict::Stale { .. } if SUBSTRATE.contains(&dependency.name.as_str()) => {}
            Verdict::Stale { resolution, latest } if locked => found.push(Seed::noted(
                &rule::FIRST_PARTY_STABLE_LATEST,
                format!(
                    "{} {} is locked at {resolution}, stable latest is {latest}; the organization Guard late-binds it [{}]",
                    dependency.ecosystem.name(),
                    dependency.name,
                    dependency.seat
                ),
            )),
            Verdict::Stale { resolution, latest } => found.push(wrong(
                &rule::FIRST_PARTY_STABLE_LATEST,
                format!(
                    "{} {} resolves to {resolution}, stable latest is {latest} [{}]",
                    dependency.ecosystem.name(),
                    dependency.name,
                    dependency.seat
                ),
            )),
            Verdict::Unread(error) => found.push(blind(
                &rule::FIRST_PARTY_STABLE_LATEST,
                format!(
                    "cannot compare {} {} {error}",
                    dependency.ecosystem.name(),
                    dependency.name
                ),
            )),
        }
    }
}
