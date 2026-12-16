use super::source::State;
use super::{Input, Report, Specs};
use crate::command::operator::value;
use crate::shape::workflow::seal::Seal;
use semver::Version;
use std::collections::BTreeSet;
use std::path::Path;

struct Parsed {
    active: bool,
    from: Option<(String, Version)>,
    retire: Vec<String>,
    audited: bool,
}

struct Judge<'a> {
    input: &'a Input<'a>,
    state: &'a State,
    parsed: &'a Parsed,
    floor: &'a Version,
}

pub(super) fn evaluate(input: &Input<'_>) -> Report {
    let mut report = Report::default();
    let Some(state) = State::load(input, &mut report) else {
        return report;
    };
    let parsed = specs(input, &state, &mut report);
    let mut floor = minimum(&state, &parsed, &report);
    if intersect(&parsed, &mut floor, &mut report) {
        report.minimum = Some(format!("v{floor}"));
    }
    let chosen = target(input.target, &mut report);
    let effective = chosen
        .as_ref()
        .map(|(_, version)| version)
        .unwrap_or(&floor);
    report.audit = audited(&parsed, effective);
    if let Some((marker, version)) = chosen {
        Judge {
            input,
            state: &state,
            parsed: &parsed,
            floor: &floor,
        }
        .check(&marker, &version, &mut report);
    }
    report
}

impl Judge<'_> {
    fn check(&self, marker: &str, version: &Version, report: &mut Report) {
        if let Err(error) = value::ascends(&self.state.listing, self.input.remote, marker) {
            report.conflicts.push(error);
        }
        for (held, branch, commit) in &self.state.lines {
            if commit != &self.state.candidate && version <= held {
                let message = if version == held {
                    format!("{branch} is already open on {}", self.input.remote)
                } else {
                    format!(
                        "{marker} does not exceed open {branch} on {}",
                        self.input.remote
                    )
                };
                report.conflicts.push(message);
            }
        }
        if let Some((point, _)) = &self.state.previous
            && let Err(error) =
                Seal::evolution(&point.marker, marker, &self.state.before, &self.state.after)
        {
            report.conflicts.push(error);
        }
        self.specs(marker, version, report);
        if version < self.floor && report.conflicts.is_empty() {
            report
                .conflicts
                .push(format!("target {marker} is below minimum v{}", self.floor));
        }
    }

    fn specs(&self, marker: &str, version: &Version, report: &mut Report) {
        if !self.parsed.active {
            return;
        }
        if let Some((from, prior)) = &self.parsed.from {
            if !follows(prior, version) {
                report
                    .conflicts
                    .push(format!("spec version {marker} does not follow {from}"));
            }
            if !self.parsed.retire.is_empty()
                && version.major == prior.major
                && version.minor == prior.minor
            {
                report
                    .conflicts
                    .push("patch spec fold forbids retiring paths".into());
            }
        }
        if report.audit && !self.parsed.audited {
            report
                .conflicts
                .push("spec rollover requires an audit record".into());
        } else if !report.audit && self.input.audit.is_some() {
            report
                .conflicts
                .push("patch spec fold rejects an audit record".into());
        }
    }
}

fn specs(input: &Input<'_>, state: &State, report: &mut Report) -> Parsed {
    let declared = state
        .manifest
        .as_ref()
        .and_then(|doc| doc.release.specs.as_ref());
    let active = declared.is_some() || specified(input);
    let retire = retires(input.retire, report);
    overlays(input.overlay, report);
    let raw = input
        .from
        .map(str::to_string)
        .or_else(|| declared.and_then(|spec| spec.version.clone()))
        .or_else(|| {
            state
                .previous
                .as_ref()
                .map(|(point, _)| point.marker.clone())
        });
    let from = raw.as_deref().and_then(|text| match stable(text) {
        Ok(held) => Some(held),
        Err(error) => {
            report.conflicts.push(error);
            None
        }
    });
    let issues = match declared {
        Some(spec) => match spec.bound() {
            Ok(bounds) => bounds.into_iter().map(|bound| bound.number).collect(),
            Err(error) => {
                report.conflicts.push(error);
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    let audited = input
        .audit
        .map(str::trim)
        .is_some_and(|text| !text.is_empty());
    if active {
        if !retire.is_empty() && from.is_none() {
            report
                .conflicts
                .push("cannot retire spec paths without a prior baseline".into());
        }
        report.specs = Some(Specs {
            from: from.as_ref().map(|(marker, _)| marker.clone()),
            retire: retire.clone(),
            overlays: input.overlay.len(),
            issues,
            audited,
        });
    }
    Parsed {
        active,
        from,
        retire,
        audited,
    }
}

fn specified(input: &Input<'_>) -> bool {
    input.from.is_some() || !input.retire.is_empty() || !input.overlay.is_empty()
}

fn minimum(state: &State, parsed: &Parsed, report: &Report) -> Version {
    let minor = !report.changes.is_empty() || !parsed.retire.is_empty();
    let mut floor = match &state.previous {
        Some((_, old)) if minor => Version::new(old.major, old.minor + 1, 0),
        Some((_, old)) => Version::new(old.major, old.minor, old.patch + 1),
        None => match &parsed.from {
            Some((_, old)) if minor => Version::new(old.major, old.minor + 1, 0),
            _ => Version::new(0, 1, 0),
        },
    };
    if let Some(highest) = &state.highest {
        let next = if highest.pre.is_empty() {
            Version::new(highest.major, highest.minor, highest.patch + 1)
        } else {
            Version::new(highest.major, highest.minor, highest.patch)
        };
        if next > floor {
            floor = next;
        }
    }
    for (version, _, commit) in &state.lines {
        let next = if commit == &state.candidate {
            version.clone()
        } else {
            Version::new(version.major, version.minor, version.patch + 1)
        };
        if next > floor {
            floor = next;
        }
    }
    floor
}

fn intersect(parsed: &Parsed, floor: &mut Version, report: &mut Report) -> bool {
    if !parsed.active {
        return true;
    }
    let Some((marker, from)) = &parsed.from else {
        return true;
    };
    let retiring = !parsed.retire.is_empty();
    let mut steps = Vec::with_capacity(3);
    if !retiring {
        steps.push(Version::new(from.major, from.minor, from.patch + 1));
    }
    steps.push(Version::new(from.major, from.minor + 1, 0));
    steps.push(Version::new(from.major + 1, 0, 0));
    if let Some(next) = steps.into_iter().find(|step| step >= floor) {
        *floor = next;
        true
    } else {
        report.conflicts.push(format!(
            "no valid spec fold version from {marker} satisfies minimum v{floor}"
        ));
        false
    }
}

fn audited(parsed: &Parsed, effective: &Version) -> bool {
    if !parsed.active {
        return false;
    }
    if !parsed.retire.is_empty() {
        return true;
    }
    parsed
        .from
        .as_ref()
        .is_some_and(|(_, from)| effective.major > from.major || effective.minor > from.minor)
}

fn target(raw: Option<&str>, report: &mut Report) -> Option<(String, Version)> {
    let raw = raw?;
    match stable(raw) {
        Ok(held) => Some(held),
        Err(error) => {
            report.conflicts.push(error);
            None
        }
    }
}

fn stable(raw: &str) -> Result<(String, Version), String> {
    let marker = value::version(raw, "stable")?;
    let version = Version::parse(marker.trim_start_matches('v'))
        .map_err(|_| format!("invalid exact version: {marker}"))?;
    if !version.build.is_empty() {
        return Err(format!("invalid exact version: {marker}"));
    }
    Ok((marker, version))
}

fn follows(from: &Version, to: &Version) -> bool {
    let patch = to.major == from.major && to.minor == from.minor && to.patch == from.patch + 1;
    let minor = to.major == from.major && to.minor == from.minor + 1 && to.patch == 0;
    let major = to.major == from.major + 1 && to.minor == 0 && to.patch == 0;
    patch || minor || major
}

fn retires(list: &[String], report: &mut Report) -> Vec<String> {
    let mut seen = BTreeSet::new();
    for path in list {
        if let Err(error) = plumb::specs::admit(path) {
            report.conflicts.push(error);
            continue;
        }
        if !seen.insert(path.clone()) {
            report
                .conflicts
                .push(format!("duplicate spec retire path: {path}"));
        }
    }
    seen.into_iter().collect()
}

fn overlays(dirs: &[std::path::PathBuf], report: &mut Report) {
    for dir in dirs {
        if let Err(error) = crate::command::release::specs::harvest::units(dir) {
            report
                .conflicts
                .push(format!("invalid overlay {}: {error}", Path::display(dir)));
        }
    }
}
