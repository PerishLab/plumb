use crate::catalog::model::Coverage;
use crate::catalog::rules::config::PLUMB_CURRENT;
use crate::command::precommit;
use crate::judge::{self, finding};
use crate::shape;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub(crate) mod dependency;
mod human;

#[derive(Serialize)]
struct Report {
    operation: &'static str,
    target: String,
    ok: bool,
    clean: bool,
    shape: Shape,
    vocabulary: Vocabulary,
    findings: Vec<finding::Finding>,
    briefs: Vec<String>,
    summary: Summary,
    coverage: Coverage,
}

#[derive(Serialize)]
struct Vocabulary {
    schema: &'static str,
    codec: &'static str,
    digest: Option<String>,
    retired: Option<usize>,
    coverage: Option<plumb::vocabulary::Coverage>,
    hits: Vec<plumb::vocabulary::Finding>,
    ok: bool,
    refusal: Option<plumb::vocabulary::Refusal>,
}

#[derive(Serialize)]
struct Shape {
    wrappers: Vec<String>,
    layout: Vec<String>,
    lanes: Vec<String>,
    publishes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    libraries: Vec<String>,
    sites: Vec<String>,
    dependencies: Vec<Dependency>,
    topology: crate::shape::topology::Report,
    law: Law,
}

pub struct Input {
    pub root: PathBuf,
    pub locked: bool,
    pub json: bool,
}

#[derive(Serialize)]
struct Dependency {
    ecosystem: &'static str,
    name: String,
    requirement: String,
    pinned: bool,
    resolution: String,
    latest: Option<String>,
    status: &'static str,
    seat: String,
}

#[derive(Serialize)]
struct Law {
    block: i64,
    path: i64,
    grants: Vec<String>,
}

#[derive(Serialize)]
struct Summary {
    #[serde(rename = "out_of_true")]
    wrong: usize,
    unknown: usize,
    blind: usize,
    noted: usize,
    lagging: usize,
}

#[locus::trace(with = crate::observation::view())]
pub fn run(input: Input) -> i32 {
    let Input { root, locked, json } = input;
    let snapshot = plumb::snapshot::Snapshot::read(&root);
    let mut held = shape::capture(&root, &snapshot);
    let release = line(&root);
    dependency::observe(
        &mut held.dependencies,
        dependency::Query {
            root: &root,
            line: release.as_deref(),
            locked,
        },
    );
    let vocabulary = match &snapshot {
        Ok(snapshot) => plumb::vocabulary::observe(snapshot),
        Err(error) => Err(error.clone()),
    };
    let mut findings = judge::judge(&held);
    if !root.join("plumb.toml").is_file() {
        findings.push(finding::Finding::new(finding::Seed::blind(
            &crate::catalog::rules::structure::DECLARATION_PRESENT,
            "plumb.toml is absent; nothing declares this repository, so nothing here was judged"
                .to_string(),
        )));
    }
    if root.join("plumb.toml").is_file() {
        findings.extend(precommit::hooks(&root).into_iter().map(|held| match held {
            precommit::hook::Finding::Wrong(evidence) => {
                finding::Finding::new(finding::Seed::wrong(&PLUMB_CURRENT, evidence))
            }
            precommit::hook::Finding::Blind(evidence) => {
                finding::Finding::new(finding::Seed::blind(&PLUMB_CURRENT, evidence))
            }
        }));
    }
    findings.extend(judge::vocabulary::judge(&vocabulary));
    findings.extend(judge::depot::runtime());
    findings.extend(judge::depot::mark());
    if let Ok(Some((report, mark))) = crate::consumption::drift::check(&root) {
        findings.push(finding::Finding::new(finding::Seed::noted(
            &PLUMB_CURRENT,
            report.summary(&mark),
        )));
    }
    let summary = Summary::new(&findings, &held.dependencies);
    let ok = summary.wrong == 0 && summary.blind == 0;
    if let Some(finding) = findings
        .iter()
        .find(|finding| matches!(finding.grade, "out of true" | "blind"))
    {
        crate::observation::fault(finding.code);
    }
    if json {
        let report = Report {
            operation: "doctor",
            target: root.display().to_string(),
            ok,
            clean: findings.is_empty(),
            shape: Shape::new(&held),
            vocabulary: Vocabulary::new(vocabulary),
            findings,
            briefs: briefs(),
            summary,
            coverage: crate::catalog::coverage(),
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&report).expect("doctor report should encode")
        );
    } else {
        human::render(human::Held {
            root: &root,
            shape: &held,
            vocabulary: &vocabulary,
            findings: &findings,
            briefs: &briefs(),
        });
    }
    i32::from(!ok)
}

fn briefs() -> Vec<String> {
    let running = plumb::version!("PLUMB");
    let Ok(rig) = plumb::rig::Rig::resolve(None, &plumb::rig::Rig::prefix(), &plumb::config::value)
    else {
        return Vec::new();
    };
    let kit = plumb::skill::Kit {
        name: "plumb".to_string(),
        home: plumb::config::home().unwrap_or_default(),
        state: std::path::PathBuf::from(&rig.home)
            .join("state")
            .join("skills.json"),
        url: rig.releases.clone(),
    };
    let Ok(records) = kit.list() else {
        return Vec::new();
    };
    records
        .iter()
        .filter(|record| record.version != running)
        .map(|record| {
            format!(
                "{} {} is {}, beside a running plumb {running}; run plumb skill upgrade",
                record.agent,
                record.path.display(),
                record.version
            )
        })
        .collect()
}

fn line(root: &Path) -> Option<String> {
    let declared =
        plumb::rig::Rig::resolve(None, &plumb::rig::Rig::prefix(), &plumb::config::value)
            .map(|rig| rig.release.version)
            .unwrap_or_default();
    plumb::datum::Tree(root).line(&declared)
}

impl Vocabulary {
    fn new(result: Result<plumb::vocabulary::Report, plumb::vocabulary::Refusal>) -> Self {
        match result {
            Ok(report) => Self {
                schema: report.schema,
                codec: report.codec,
                digest: Some(report.digest),
                retired: Some(report.retired),
                coverage: Some(report.coverage),
                hits: report.hits,
                ok: report.pass,
                refusal: None,
            },
            Err(refusal) => Self {
                schema: plumb::vocabulary::SCHEMA,
                codec: plumb::vocabulary::CODEC,
                digest: None,
                retired: None,
                coverage: None,
                hits: Vec::new(),
                ok: false,
                refusal: Some(refusal),
            },
        }
    }
}

impl Shape {
    fn new(held: &shape::Shape) -> Self {
        Self {
            wrappers: held.wrappers.iter().cloned().collect(),
            layout: held.dirs.iter().cloned().collect(),
            lanes: held.lanes.iter().cloned().collect(),
            publishes: held.ships.iter().cloned().collect(),
            libraries: held.release.libraries.clone(),
            sites: held.sites.iter().cloned().collect(),
            topology: held.topology.clone(),
            dependencies: held
                .dependencies
                .held
                .iter()
                .map(|dependency| Dependency {
                    ecosystem: dependency.ecosystem.name(),
                    name: dependency.name.clone(),
                    requirement: dependency.requirement.clone(),
                    pinned: dependency.pinned,
                    resolution: dependency.resolution.clone(),
                    latest: dependency.latest.clone(),
                    status: dependency::status(dependency),
                    seat: dependency.seat.clone(),
                })
                .collect(),
            law: Law {
                block: held.block.unwrap_or(0),
                path: held.path.unwrap_or(0),
                grants: held.grants.iter().cloned().collect(),
            },
        }
    }
}

impl Summary {
    fn new(findings: &[finding::Finding], dependencies: &shape::Dependencies) -> Self {
        Self {
            lagging: dependency::lagging(dependencies),
            wrong: findings
                .iter()
                .filter(|finding| finding.grade == "out of true")
                .count(),
            unknown: findings
                .iter()
                .filter(|finding| finding.grade == "unknown shape")
                .count(),
            blind: findings
                .iter()
                .filter(|finding| finding.grade == "blind")
                .count(),
            noted: findings
                .iter()
                .filter(|finding| finding.grade == "noted")
                .count(),
        }
    }
}
