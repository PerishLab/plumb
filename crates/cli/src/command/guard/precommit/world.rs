use super::super::workflow::{simplex, tree::Tree};
pub(super) use super::super::world::digest;
use super::{Selection, action::Binding, environment, tree::Index};
use crate::command::cache::transport::Carrier;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) struct Check {
    pub proof: plumb::guard::Action,
    pub commands: Vec<Vec<String>>,
    pub exclusions: Vec<String>,
    pub execution: Option<std::sync::Arc<plumb::config::Execution>>,
    pub material: String,
    pub protection: Option<crate::execution::lock::Protection>,
    pub brand: Option<crate::consumption::brand::Prepared>,
    pub specs: Option<BTreeMap<String, Vec<u8>>>,
}

pub(super) struct Prepared {
    pub checks: Vec<Check>,
    pub resolution: Option<plumb::packages::Resolution>,
    pub depot: String,
    pub material: String,
    pub context: Option<Carrier>,
    pub channels: Option<plumb::packages::Channels>,
}

impl Prepared {
    pub fn new(
        root: &Path,
        index: &Index,
        selection: Selection,
        seat: Option<&Path>,
    ) -> Result<Self, String> {
        Self::controlled((root, index), selection, seat, &mut Default::default())
    }

    pub(super) fn controlled(
        (root, index): (&Path, &Index),
        selection: Selection,
        seat: Option<&Path>,
        controls: &mut super::super::runtime::Controls,
    ) -> Result<Self, String> {
        let rules = plumb::depot::rules()?;
        let depot = rules.mark().to_string();
        let (locked, observed, channels) = packages(index, selection)?;
        index.settle()?;
        let resolution = Some(locked);
        let captured = Tree::read(&index.root, None)?;
        let manifest = captured.text("plumb.toml")?;
        let product = crate::shape::product::named(manifest.as_deref())?;
        let topology = crate::shape::topology::world(&index.root, manifest.as_deref())?;
        index.settle()?;
        let prepared = selection.checks(&captured, &product)?;
        if captured.has("simplex.toml") {
            controls.require("simplex")?;
        }
        if manifest
            .as_deref()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|doc| doc.contains_key("ectropy"))
        {
            controls.require("ectropy")?;
        }
        for check in &prepared {
            if let Some(name) = check.name.strip_prefix("guard/") {
                controls.require(name)?;
            }
        }
        let protection = crate::execution::lock::Protection::read(
            &index.root,
            !matches!(selection, Selection::Compiler),
            prepared.iter().map(|check| check.name.as_str()),
            resolution.clone(),
        )?;
        let observation = prepared
            .iter()
            .any(|check| check.name == "guard/plumb")
            .then(|| match observed {
                Some(observed) => Ok(observed),
                None => plumb::packages::Observation::npm(&index.root, "local-locked"),
            })
            .transpose()?;
        let context = Carrier::read(&index.root)?;
        let inputs = std::env::vars_os().collect::<Vec<_>>();
        let mut checks = Vec::new();
        for mut item in prepared {
            let input = crate::shape::topology::bind(&item.name, item.input, topology.as_deref());
            let input =
                super::suite::bind(&captured, (&item.name, &product), input, channels.as_ref())?;
            let (input, brand) = crate::consumption::brand::prepare(
                (&item.name, input),
                &index.root,
                resolution.as_ref(),
            )?;
            let (exclusions, policy) = if item.name == "guard/web" {
                super::suite::prepare(&index.root, &mut item.commands)?
            } else {
                Default::default()
            };
            let mut probes = item
                .manifest
                .as_deref()
                .map(|m| crate::catalog::probe::read(m, item.paths.iter().map(String::as_str)))
                .transpose()?
                .unwrap_or_default();
            for (at, probe) in item.probes.into_iter().enumerate() {
                probes.insert(format!("workflow.probe.{}.{at}", item.name), vec![probe]);
            }
            let mut programs = crate::catalog::probe::programs(&probes)?;
            programs.extend(item.tools);
            programs.extend(item.commands.iter().filter_map(|c| c.first().cloned()));
            if seat.is_some() {
                programs.push("cargo".into());
            }
            if programs.iter().any(|program| program == "cargo") {
                programs.push("rustc".into());
            }
            let mut env = super::environment::capture(root, &programs, &inputs)?;
            if item.name != "guard/plumb" {
                env = env.combine(policy.environment()?)?;
            }
            if let Some(context) = &context {
                env = context.bind(env)?;
            }
            if let Some(seat) = seat {
                env = super::environment::managed(env, seat)?;
            }
            let mut execution = controls.execution(&item.name, env, &index.root, &programs)?;
            let mut specs = None;
            let input = match (item.name.as_str(), &protection) {
                ("guard/simplex", _) => {
                    let bound = simplex::bind(&captured, input, &mut execution)?;
                    if bound.specs.as_ref().is_some_and(|files| !files.is_empty()) {
                        item.commands.push(vec![
                            "simplex".into(),
                            "specs".into(),
                            ".simplex/specs".into(),
                        ]);
                        specs = bound.specs;
                    }
                    bound.input
                }
                (_, Some(held)) => held.bind(&item.name, &input),
                _ => input,
            };
            let mut material = None;
            let hash = |execution: &plumb::config::Execution| {
                let bound = Binding {
                    execution: Some(execution),
                    probes: &probes,
                };
                digest(&item.name, &input, &item.commands, &bound)
            };
            if matches!(item.name.as_str(), "guard/plumb" | "guard/ectropy") {
                material = Some(hash(&execution)?.material);
                let mut env = execution.environment;
                if item.name == "guard/plumb" {
                    env = environment::observed(env, observation.as_ref())?;
                }
                if product != "plumb" || (item.name == "guard/ectropy" && rules.pinned().is_some())
                {
                    env = environment::depot(env, rules)?;
                }
                execution.environment = env;
            }
            let world = match item.name.as_str() {
                "guard/simplex" => execution.portable(hash),
                _ => hash(&execution),
            }?;
            let proof = plumb::guard::Action {
                name: item.name,
                input,
                world: world.proof,
            };
            let check = Check {
                material: material.unwrap_or(world.material),
                protection: None,
                brand,
                specs,
                proof,
                commands: item.commands,
                exclusions,
                execution: Some(std::sync::Arc::new(execution)),
            };
            super::cargo::register(&mut checks, protection.as_ref(), &depot, check)?;
        }
        let materials: Vec<_> = checks.iter().map(|c| c.material.clone()).collect();
        let material = super::super::world::material(&materials)?;
        Ok(Self {
            checks,
            resolution,
            depot,
            material,
            context,
            channels,
        })
    }

    pub fn reused(&self, root: &Path, tree: &str) -> Option<plumb::guard::Descriptor> {
        plumb::guard::staged(root, tree).ok().filter(|proof| {
            let actions = self.checks.iter().map(|check| &check.proof);
            proof.depot == self.depot
                && proof.actions.iter().eq(actions)
                && proof.resolution == self.resolution
        })
    }
}

type Packages = (
    plumb::packages::Resolution,
    Option<plumb::packages::Observation>,
    Option<plumb::packages::Channels>,
);

fn packages(index: &Index, selection: Selection) -> Result<Packages, String> {
    if !matches!(selection, Selection::Latest) {
        return Ok((
            plumb::packages::locked(&index.root, "local-locked")?,
            None,
            None,
        ));
    }
    let (locked, observed, channels) = crate::diagnostic::measure("packages.resolve", || {
        crate::command::packages::observed(&index.root, "ci-latest")
    })?;
    Ok((
        locked,
        Some(plumb::packages::Observation::new(observed)),
        Some(channels),
    ))
}
