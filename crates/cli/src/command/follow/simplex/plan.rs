use super::super::work::git;
use crate::command::guard::workflow::{simplex, tree::Tree};
use crate::shape::workflow::coordinate::Coordinate;
use crate::shape::workflow::simplex::Evidence;
use crate::shape::workflow::simplex::graph::{self, Edges, Key};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub(super) struct Plan {
    pub roots: Vec<Root>,
    pub checks: Vec<Check>,
}

pub(super) struct Root {
    pub path: PathBuf,
    pub tree: String,
    pub manifest: Option<String>,
}

pub(super) struct Check {
    pub root: usize,
    pub seat: String,
    pub consumer: Coordinate,
    pub requires: Vec<Coordinate>,
    pub proposal: Coordinate,
    pub selected: Result<Coordinate, String>,
    pub depth: usize,
}

struct Lemma {
    root: usize,
    seat: String,
    coordinate: Coordinate,
    dependencies: Vec<Coordinate>,
}

impl Plan {
    pub fn read(
        paths: impl Iterator<Item = PathBuf>,
        candidate: &Coordinate,
    ) -> Result<Self, String> {
        let mut roots = Vec::new();
        let mut lemmas = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for path in paths {
            let path = path
                .canonicalize()
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if seen.insert(path.clone()) {
                let (root, evidence) = Root::read(path)?;
                collect(&mut lemmas, roots.len(), evidence)?;
                roots.push(root);
            }
        }
        Ok(Self {
            roots,
            checks: plan(&lemmas, candidate)?,
        })
    }
}

impl Root {
    fn read(path: PathBuf) -> Result<(Self, Evidence), String> {
        let tree = git(&path, &["write-tree"])?;
        let source = Tree::read(&path, Some(&tree))?;
        if !simplex::workspace(&source)? || source.has("Cargo.toml") {
            return Err(format!(
                "{} must be a pure Simplex workspace",
                path.display()
            ));
        }
        let manifest = source.text("plumb.toml")?;
        if let Some(text) = &manifest {
            plumb::specs::Manifest::admit(text)?;
        }
        let evidence = source.simplex()?;
        Ok((
            Self {
                path,
                tree,
                manifest,
            },
            evidence,
        ))
    }
}

fn collect(
    lemmas: &mut BTreeMap<Key, Lemma>,
    root: usize,
    evidence: Evidence,
) -> Result<(), String> {
    for member in &evidence.lemmas {
        let applies = |seat: &str| seat == "simplex.toml" || seat == member.seat;
        let mut dependencies: Vec<_> = evidence
            .external
            .iter()
            .filter(|edge| applies(&edge.seat))
            .map(|edge| edge.coordinate.clone())
            .collect();
        for reference in evidence
            .references
            .iter()
            .filter(|held| applies(&held.seat))
        {
            let target = evidence
                .lemmas
                .iter()
                .find(|lemma| lemma.coordinate.name == reference.name)
                .ok_or_else(|| {
                    format!(
                        "{} cannot resolve workspace lemma {}",
                        reference.seat, reference.name
                    )
                })?;
            dependencies.push(target.coordinate.clone());
        }
        let node = Lemma {
            root,
            seat: member.seat.clone(),
            coordinate: member.coordinate.clone(),
            dependencies,
        };
        if lemmas.insert(member.coordinate.key(), node).is_some() {
            return Err(format!(
                "multiple source lemmas for {}",
                member.coordinate.display()
            ));
        }
    }
    Ok(())
}

fn plan(lemmas: &BTreeMap<Key, Lemma>, candidate: &Coordinate) -> Result<Vec<Check>, String> {
    let upstream = candidate.key();
    let mut dependents = Edges::new();
    for (consumer, node) in lemmas {
        for dependency in &node.dependencies {
            let key = dependency.key();
            let producer = if key == upstream {
                Some(candidate)
            } else {
                lemmas.get(&key).map(|lemma| &lemma.coordinate)
            };
            if let Some(producer) = producer
                && producer.compatible(dependency)?
            {
                dependents.entry(key).or_default().insert(consumer.clone());
            }
        }
    }
    let edges = affected(&upstream, &dependents);
    if edges.len() > graph::NODES
        && let Some(((scope, name), _)) = edges.iter().nth(graph::NODES)
    {
        return Err(format!(
            "Simplex reverse dependency graph exceeds node limit {} at {scope}/{name}",
            graph::NODES
        ));
    }
    let mut checks = Vec::new();
    for (key, depth) in graph::order(&edges)? {
        if key == upstream {
            continue;
        }
        let lemma = &lemmas[&key];
        checks.push(Check {
            root: lemma.root,
            seat: lemma.seat.clone(),
            consumer: lemma.coordinate.clone(),
            requires: lemma.dependencies.clone(),
            proposal: candidate.clone(),
            selected: selected(lemmas, lemma, candidate),
            depth,
        });
    }
    Ok(checks)
}

fn affected(upstream: &Key, dependents: &Edges) -> Edges {
    let mut edges = Edges::from([(upstream.clone(), BTreeSet::new())]);
    let mut pending = vec![upstream.clone()];
    let mut seen = BTreeSet::new();
    while let Some(key) = pending.pop() {
        if seen.insert(key.clone())
            && let Some(consumers) = dependents.get(&key)
        {
            for consumer in consumers {
                edges
                    .entry(consumer.clone())
                    .or_default()
                    .insert(key.clone());
                pending.push(consumer.clone());
            }
        }
    }
    edges
}

fn selected(
    lemmas: &BTreeMap<Key, Lemma>,
    consumer: &Lemma,
    candidate: &Coordinate,
) -> Result<Coordinate, String> {
    let mut requirements = BTreeMap::from([(candidate.key(), candidate.clone())]);
    let mut pending = consumer.dependencies.iter().collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    while let Some(needed) = pending.pop() {
        graph::admit(&mut requirements, needed)
            .map_err(|error| format!("{}: {error}", consumer.coordinate.display()))?;
        if needed.key() != candidate.key()
            && seen.insert(needed)
            && let Some(lemma) = lemmas.get(&needed.key())
            && lemma.coordinate.compatible(needed)?
        {
            pending.extend(&lemma.dependencies);
        }
    }
    Ok(requirements[&candidate.key()].clone())
}
