use super::course::Course;
use super::wharf::launch::{Launch, launch};
use crate::shape::release::Spec;
use clap::Args;
use plumb::depot::v3::{Generation, Kind, Query};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

mod brief;
mod configuration;
mod goods;
mod yard;

use goods::{Consignment, Good, SCHEMA};

const WORKFLOW: &str = "depot.yml";

#[derive(Args)]
#[group(skip)]
pub struct Consign {
    #[arg(long)]
    pub(super) version: String,
    #[arg(long, value_parser = ["changelog", "skill", "scene", "configuration"])]
    pub(super) kind: String,
    #[arg(long, value_name = "DIR")]
    pub(super) dir: Option<PathBuf>,
    #[arg(long = "no-watch")]
    pub(super) unwatched: bool,
    #[arg(long = "dry-run")]
    pub(super) dry: bool,
}

struct Lodging<'a> {
    spec: &'a Spec,
    channel: &'a str,
    marker: &'a str,
    kind: Kind,
}

pub(super) fn consign(options: Consign) -> Result<String, String> {
    let root = super::worktree::root()?;
    let marker = if options.version.starts_with('v') {
        options.version.clone()
    } else {
        format!("v{}", options.version)
    };
    let channel = super::super::release::channel(&marker)?;
    let spec = Spec::controller(&root)?;
    let origin = text(&root, &["remote", "get-url", "origin"])?;
    let repository = super::wharf::repository(&origin)?;
    stands(&root, &marker)?;
    let (objects, kind) = gathered(&options, &root, &spec, &marker)?;
    let (body, digest) = Consignment {
        schema: SCHEMA,
        repository: &repository,
        marker: &marker,
        kind: &options.kind,
        objects: &objects,
    }
    .encode()?;
    let key = format!("{repository}/{marker}/{}/{digest}.json", options.kind);
    let mut course = Course::new(options.dry);
    let placed = course.step(format!("PUT yard {key} (if-none-match)"), || {
        yard::write(&key, &body)
    })?;
    let fields = [
        format!("repository={repository}"),
        format!("marker={marker}"),
        format!("kind={}", options.kind),
        format!("digest={digest}"),
    ];
    let watch = !options.unwatched;
    let launched = launch(
        &mut course,
        Launch {
            workflow: WORKFLOW,
            fields: &fields,
            watch,
        },
    )?;
    let (Some(placed), Some(url)) = (placed, launched) else {
        return Ok(course.plan());
    };
    if !watch {
        return Ok(format!("{placed} {digest}; lodging at {url}"));
    }
    let lodging = Lodging {
        spec: &spec,
        channel: &channel,
        marker: &marker,
        kind,
    };
    lodged(&lodging, &objects).map(|generation| {
        format!(
            "{placed} {digest}; lodged {} generation {generation} for {marker} through {url}",
            options.kind
        )
    })
}

fn gathered(
    options: &Consign,
    root: &Path,
    spec: &Spec,
    marker: &str,
) -> Result<(Vec<Good>, Kind), String> {
    let kind = match options.kind.as_str() {
        "scene" => Kind::Scene,
        "skill" => Kind::Skill,
        "changelog" => Kind::Changelog,
        "configuration" => Kind::Configuration,
        _ => return Err(format!("unknown depot kind {}", options.kind)),
    };
    if kind == Kind::Skill && !spec.skill {
        return Err(format!("{} declares no skill to consign", spec.product));
    }
    let dir = options
        .dir
        .as_deref()
        .ok_or_else(|| format!("a {} consigns its materials in --dir", options.kind))?;
    match kind {
        Kind::Skill => return Ok((vec![brief::read(dir)?.good()], kind)),
        Kind::Changelog => {
            crate::command::changelog::prove(root, dir, marker)?;
        }
        Kind::Scene => {}
        Kind::Configuration => configuration::vet(dir, &spec.product)?,
        _ => return Err(format!("{} cannot be consigned", kind.label())),
    }
    Ok((goods::directory(dir)?, kind))
}

pub(in crate::command) fn prove(root: &Path, dir: &Path) -> Result<String, String> {
    let spec = Spec::controller(root)?;
    if !spec.skill {
        return Err(format!("{} declares no skill on Depot", spec.product));
    }
    Ok(brief::read(dir)?.report())
}

pub(super) fn brief(dir: &Path) -> Result<(), String> {
    brief::read(dir).map(|_| ())
}

fn lodged(lodging: &Lodging<'_>, objects: &[Good]) -> Result<String, String> {
    let source = super::owed::source(lodging.spec);
    let found = Generation::latest(Query {
        source: &source,
        product: &lodging.spec.product,
        channel: lodging.channel,
        version: lodging.marker,
        kind: lodging.kind,
    })?
    .ok_or_else(|| {
        format!(
            "{source} holds no {} for {} after the lodge",
            lodging.kind.label(),
            lodging.marker
        )
    })?;
    let standing = found
        .manifest
        .objects
        .iter()
        .map(|held| (held.path.clone(), held.sha256.clone(), held.executable))
        .collect::<BTreeSet<_>>();
    let wanted = objects
        .iter()
        .map(|held| (held.path.clone(), held.sha256.clone(), held.executable))
        .collect::<BTreeSet<_>>();
    if standing != wanted {
        return Err(format!(
            "the standing {} generation {} does not hold what was consigned",
            lodging.kind.label(),
            found.pointer.generation
        ));
    }
    if lodging.kind == Kind::Configuration {
        configuration::Check {
            source: &source,
            product: &lodging.spec.product,
            channel: lodging.channel,
            marker: lodging.marker,
            generation: &found.pointer.generation,
        }
        .verify()?;
    }
    Ok(found.pointer.generation)
}

fn stands(root: &Path, marker: &str) -> Result<(), String> {
    let reference = format!("refs/tags/{marker}");
    if text(root, &["rev-parse", "--verify", "-q", &reference]).is_ok() {
        return Ok(());
    }
    text(
        root,
        &[
            "fetch",
            "--no-tags",
            "origin",
            &format!("{reference}:{reference}"),
        ],
    )
    .map(|_| ())
    .map_err(|_| format!("origin holds no marker {marker}; consign describes a stamped release"))
}

fn text(root: &Path, args: &[&str]) -> Result<String, String> {
    let started = std::time::Instant::now();
    let result = plumb::config::detached("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run git: {error}"));
    plumb::observation::git(
        args,
        started,
        result.as_ref().is_ok_and(|out| out.status.success()),
    );
    let output = result?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
    }
    Err(format!(
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

#[cfg(all(test, unix))]
mod proof;

#[cfg(test)]
mod confirm;
