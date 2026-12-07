use super::Dispatch;
use super::course::Course;
use super::owed::successor::Stage;
use super::value;
use plumb::seat::release::{Authority, Distribution, Marker};
use std::path::Path;
use std::process::Output;

pub(super) mod launch;
mod record;
use record::next;
mod simplex;
pub(super) mod status;

const WORKFLOW: &str = "ship.yml";
const PRERELEASES: [&str; 2] = ["rc", "beta"];
const STABLE: &str = "stable";

pub(in crate::command) fn stamp(
    raw: &str,
    remote: &str,
    dry: bool,
    successor: Option<&str>,
) -> Result<String, String> {
    let held = crate::command::changelog::stamped(raw);
    let channel = super::super::release::channel(&held)?;
    if channel != STABLE && !PRERELEASES.contains(&channel.as_str()) {
        return Err(format!(
            "{held} is not an rc, beta or {STABLE} marker; wharf distribution stamps only those"
        ));
    }
    let version = value::version(&held, &channel)?;
    let base = version.split('-').next().unwrap_or(&version).to_string();
    let branch = value::branch(&base);
    let root = super::worktree::root()?;
    let url = text(
        "read the remote",
        git(&root, &["remote", "get-url", remote])?,
    )?;
    repository(&url)?;
    let listing = text(
        "list the remote",
        git(&root, &["ls-remote", "--heads", "--tags", remote])?,
    )?;
    value::ascends(&listing, remote, &version)?;
    let spec = crate::shape::release::Spec::controller(&root)?;
    let seat = super::owed::Seat {
        root: &root,
        remote,
        listing: &listing,
        spec: &spec,
    };
    seat.ordinary(&version, successor)?;
    let head = reference(&listing, &format!("refs/heads/{branch}")).ok_or_else(|| {
        format!("{remote} has no {branch}; a marker stands only on its release line")
    })?;
    let authority = Authority::new(&super::super::release::authority(&root)?)?;
    let read = |marker: &str| {
        authority.read(&Marker {
            channel: channel.clone(),
            marker: marker.to_string(),
        })
    };
    let message = if channel == STABLE {
        if reference(&listing, &format!("refs/tags/{version}")).is_some() {
            return Err(format!(
                "{version} already stands; a stable marker never moves"
            ));
        }
        record::unmoved(read(&version)?.as_ref(), &version, &head)?;
        let promoted = promoted(&listing, &base, &head, |channel, marker| {
            authority.read(&Marker {
                channel: channel.to_string(),
                marker: marker.to_string(),
            })
        })?;
        format!("{version}\n\npromotes {promoted}")
    } else {
        let expected = next(&listing, &base, &channel);
        if version != format!("{base}-{channel}.{expected}") {
            return Err(format!(
                "{version} skips the line; the next {channel} marker on {branch} is {base}-{channel}.{expected}"
            ));
        }
        version.clone()
    };
    if spec.simplex.is_some() {
        simplex::Stamp {
            root: &root,
            remote,
            listing: &listing,
            version: &version,
            head: &head,
        }
        .verify()?;
    }
    let route = match successor {
        Some(blob) => seat.successor(blob, &version, Stage::Stamp(&head, &message))?,
        None => remote.to_string(),
    };
    let remote = route.as_str();
    let mut course = Course::new(dry);
    course.step(format!("fetch {branch} from {remote}"), || {
        text(
            "fetch the release line",
            git(&root, &["fetch", remote, &format!("refs/heads/{branch}")])?,
        )
    })?;
    course.step(format!("git tag -a {version} {head}"), || {
        text(
            "stamp the marker",
            git(&root, &["tag", "-a", &version, &head, "-m", &message])?,
        )
    })?;
    course.step(format!("git push {remote} refs/tags/{version}"), || {
        text(
            "publish the marker",
            git(&root, &["push", remote, &format!("refs/tags/{version}")])?,
        )
    })?;
    if course.dry() {
        return Ok(course.plan());
    }
    let promotes = message
        .lines()
        .last()
        .filter(|line| line.starts_with("promotes "))
        .map(|line| format!(", {line}"))
        .unwrap_or_default();
    Ok(format!("stamped {version} at {head} on {branch}{promotes}"))
}

fn promoted(
    listing: &str,
    base: &str,
    head: &str,
    read: impl Fn(&str, &str) -> Result<Option<Distribution>, String>,
) -> Result<String, String> {
    let mut held = Vec::new();
    for channel in PRERELEASES {
        let prefix = format!("refs/tags/{base}-{channel}.");
        let mut numbers = listing
            .lines()
            .filter_map(|line| {
                let (object, name) = line.split_once('\t')?;
                let number = name
                    .strip_prefix(&prefix)?
                    .strip_suffix("^{}")?
                    .parse::<u64>()
                    .ok()?;
                (object == head).then_some(number)
            })
            .collect::<Vec<_>>();
        numbers.sort_unstable_by(|left, right| right.cmp(left));
        held.extend(
            numbers
                .into_iter()
                .map(|number| (channel, format!("{base}-{channel}.{number}"))),
        );
    }
    if held.is_empty() {
        return Err(format!(
            "no rc or beta marker stands at {head}; a stable marker promotes a shipped prerelease"
        ));
    }
    for (channel, marker) in held {
        if super::owed::shipped(read(channel, &marker)?.as_ref(), head) {
            return Ok(marker);
        }
    }
    Err(format!(
        "no prerelease marker at {head} has completed its distribution; ship one before promoting it"
    ))
}

pub(super) fn dispatch(options: Dispatch) -> Result<String, String> {
    super::super::release::channel(&options.marker)?;
    let root = super::worktree::root()
        .map_err(|error| format!("ship dispatch runs in the product's repository: {error}"))?;
    let origin = repository(&text(
        "read the remote",
        git(&root, &["remote", "get-url", "origin"])?,
    )?)?;
    let repo = if options.repo.is_empty() {
        origin.clone()
    } else {
        options.repo.clone()
    };
    if repo != origin {
        return Err(format!(
            "--repo {repo} is not this repository's origin {origin}; dispatch runs in the product's repository"
        ));
    }
    let listing = text(
        "list the remote",
        git(&root, &["ls-remote", "--heads", "--tags", "origin"])?,
    )?;
    if reference(&listing, &format!("refs/tags/{}", options.marker)).is_none() {
        return Err(format!("{repo} has no marker {}", options.marker));
    }
    value::ascends(&listing, "origin", &options.marker)?;
    let spec = crate::shape::release::Spec::controller(&root)?;
    let commit = reference(&listing, &format!("refs/tags/{}^{{}}", options.marker))
        .or_else(|| reference(&listing, &format!("refs/tags/{}", options.marker)))
        .unwrap_or_default();
    if !options.dry {
        let channel = super::super::release::channel(&options.marker)?;
        let held = Authority::new(&spec.authority)?.read(&Marker {
            channel,
            marker: options.marker.clone(),
        })?;
        record::unmoved(held.as_ref(), &options.marker, &commit)?;
    }
    let seat = super::owed::Seat {
        root: &root,
        remote: "origin",
        listing: &listing,
        spec: &spec,
    };
    if let Some(blob) = options.successor.as_deref() {
        seat.successor(blob, &options.marker, Stage::Dispatch(&commit))?;
    } else {
        seat.require(&options.marker)?;
    }
    let mut course = Course::new(options.dry);
    let fields = [
        format!("repository={repo}"),
        format!("marker={}", options.marker),
    ];
    let launched = launch::launch(
        &mut course,
        launch::Launch {
            workflow: WORKFLOW,
            fields: &fields,
            watch: false,
        },
    )?;
    match launched {
        None => Ok(course.plan()),
        Some(url) if options.watch => {
            launch::wait(&url)?;
            let channel = super::super::release::channel(&options.marker)?;
            let record = Authority::new(&spec.authority)?.read(&Marker {
                channel,
                marker: options.marker.clone(),
            })?;
            if options.successor.is_some()
                && record.as_ref().is_none_or(|item| item.commit != commit)
            {
                return Err(format!(
                    "{url}: successor distribution source differs from {commit}"
                ));
            }
            let said = status::verdict(record, &options.marker, launch::identity(&url))
                .map_err(|error| format!("{url}: {error}"))?;
            let tail = super::owed::settle::after(&seat, &options.marker, &commit);
            Ok(format!("{url}\n{said}{tail}"))
        }
        Some(url) => Ok(url),
    }
}

pub(super) fn repository(url: &str) -> Result<String, String> {
    let path = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .ok_or_else(|| {
            format!(
                "{url} is not a GitHub remote; markers are stamped where wharf distributes from"
            )
        })?;
    Ok(path.trim_end_matches(".git").to_string())
}

pub(super) fn reference(listing: &str, name: &str) -> Option<String> {
    listing.lines().find_map(|line| {
        let (object, held) = line.split_once('\t')?;
        (held == name).then(|| object.to_string())
    })
}

pub(super) fn git(root: &Path, args: &[&str]) -> Result<Output, String> {
    let started = std::time::Instant::now();
    let result = plumb::config::detached("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run \"git\": {error}"));
    let ok = result.as_ref().is_ok_and(|out| out.status.success());
    plumb::observation::git(args, started, ok);
    result
}

pub(super) fn text(deed: &str, output: Output) -> Result<String, String> {
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(format!(
            "cannot {deed}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod proof;
