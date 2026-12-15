use super::store::{Parcel, agrees};
use super::{Coordinate, Seal};
use crate::shape::workflow::simplex::graph::{self, Edges, Key};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Selection = BTreeMap<Key, Coordinate>;

pub(super) fn select(
    roots: &[Coordinate],
    acquire: impl Fn(&Coordinate) -> Result<Parcel, String>,
) -> Result<Vec<Seal>, String> {
    let mut initial = Selection::new();
    for root in roots {
        graph::admit(&mut initial, root)?;
        if initial.len() > graph::NODES {
            return Err(limit(root));
        }
    }
    let mut selected = initial.clone();
    let mut seen = BTreeSet::new();
    let mut parcels = BTreeMap::new();
    while seen.insert(selected.clone()) {
        let mut pass = Pass::new(&initial);
        pass.scan(&selected, &mut parcels, &acquire)?;
        if selected == pass.coordinates {
            return pass.finish(parcels);
        }
        selected = pass.coordinates;
    }
    Err("Simplex dependency coordinates do not converge".into())
}

struct Pass {
    coordinates: Selection,
    edges: Edges,
    conflicts: BTreeMap<Key, String>,
    pending: VecDeque<Key>,
}

impl Pass {
    fn new(initial: &Selection) -> Self {
        Self {
            coordinates: initial.clone(),
            edges: Edges::new(),
            conflicts: BTreeMap::new(),
            pending: initial.keys().cloned().collect(),
        }
    }

    fn scan(
        &mut self,
        selected: &Selection,
        parcels: &mut BTreeMap<Coordinate, Parcel>,
        acquire: &impl Fn(&Coordinate) -> Result<Parcel, String>,
    ) -> Result<(), String> {
        while let Some(key) = self.pending.pop_front() {
            if self.edges.contains_key(&key) || self.conflicts.contains_key(&key) {
                continue;
            }
            let requested = &self.coordinates[&key];
            let chosen = match selected.get(&key) {
                Some(prior) if requested.compatible(prior)? => requested.latest(prior)?,
                _ => requested.clone(),
            };
            if let std::collections::btree_map::Entry::Vacant(entry) = parcels.entry(chosen.clone())
            {
                entry.insert(acquire(&chosen)?);
            }
            self.visit(key, &parcels[&chosen].seal)?;
        }
        Ok(())
    }

    fn visit(&mut self, key: Key, seal: &Seal) -> Result<(), String> {
        let mut direct = BTreeSet::new();
        for dependency in &seal.dependencies {
            let coordinate = &dependency.coordinate;
            let nested = coordinate.key();
            if !self.coordinates.contains_key(&nested) && self.coordinates.len() >= graph::NODES {
                return Err(limit(coordinate));
            }
            if let Err(error) = graph::admit(&mut self.coordinates, coordinate) {
                self.conflicts.entry(nested.clone()).or_insert(error);
            }
            direct.insert(nested.clone());
            self.pending.push_back(nested);
        }
        self.edges.insert(key, direct);
        Ok(())
    }

    fn finish(self, mut parcels: BTreeMap<Coordinate, Parcel>) -> Result<Vec<Seal>, String> {
        if let Some(error) = self.conflicts.into_values().next() {
            return Err(error);
        }
        if self.coordinates.len() > graph::NODES
            && let Some(coordinate) = self.coordinates.values().nth(graph::NODES)
        {
            return Err(limit(coordinate));
        }
        graph::order(&self.edges)?;
        verify(&self.coordinates, &parcels)?;
        self.coordinates
            .values()
            .map(|coordinate| {
                parcels
                    .remove(coordinate)
                    .ok_or_else(|| {
                        format!("missing selected Simplex seal {}", coordinate.display())
                    })
                    .and_then(Parcel::install)
            })
            .collect()
    }
}

fn verify(selected: &Selection, parcels: &BTreeMap<Coordinate, Parcel>) -> Result<(), String> {
    for coordinate in selected.values() {
        let seal = &parcels[coordinate].seal;
        for pin in &seal.dependencies {
            let chosen = &selected[&pin.coordinate.key()];
            let held = &parcels[chosen].seal;
            if chosen == &pin.coordinate {
                agrees(held, Some(pin))?;
            } else if held.api != pin.api || held.abi != pin.abi {
                return Err(format!(
                    "{} changes the API or ABI pinned by {} at {}",
                    chosen.display(),
                    coordinate.display(),
                    pin.coordinate.display()
                ));
            }
        }
    }
    Ok(())
}

fn limit(coordinate: &Coordinate) -> String {
    format!(
        "Simplex world exceeds dependency node limit {} at {}",
        graph::NODES,
        coordinate.display()
    )
}
