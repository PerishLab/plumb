use crate::shape::workflow::coordinate::Coordinate;
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: &str = "plumb.simplex-world/v2";
pub const NODES: usize = 256;
pub type Key = (String, String);
pub type Edges = BTreeMap<Key, BTreeSet<Key>>;

pub fn admit(held: &mut BTreeMap<Key, Coordinate>, coordinate: &Coordinate) -> Result<(), String> {
    let key = coordinate.key();
    let resolved = match held.get(&key) {
        Some(previous) => previous.latest(coordinate)?,
        None => coordinate.clone(),
    };
    held.insert(key, resolved);
    Ok(())
}

pub fn order(edges: &Edges) -> Result<Vec<(Key, usize)>, String> {
    if edges.len() > NODES
        && let Some(((scope, name), _)) = edges.iter().nth(NODES)
    {
        return Err(format!(
            "Simplex world exceeds dependency node limit {NODES} at {scope}/{name}"
        ));
    }
    let mut waiting: BTreeMap<_, _> = edges
        .iter()
        .map(|(key, direct)| (key.clone(), direct.len()))
        .collect();
    let mut reverse = Edges::new();
    for (consumer, direct) in edges {
        for dependency in direct {
            reverse
                .entry(dependency.clone())
                .or_default()
                .insert(consumer.clone());
        }
    }
    let mut ready: BTreeSet<_> = waiting
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(key, _)| key.clone())
        .collect();
    let mut sorted = Vec::new();
    let mut depths = BTreeMap::new();
    while let Some(key) = ready.pop_first() {
        let depth = depths.get(&key).copied().unwrap_or(0);
        for consumer in reverse.get(&key).into_iter().flatten() {
            let held = depths.entry(consumer.clone()).or_insert(0);
            *held = (*held).max(depth + 1);
            let count = waiting
                .get_mut(consumer)
                .ok_or("Simplex graph has no pending consumer")?;
            *count -= 1;
            if *count == 0 {
                ready.insert(consumer.clone());
            }
        }
        waiting.remove(&key);
        sorted.push((key, depth));
    }
    if let Some(((scope, name), _)) = waiting.first_key_value() {
        return Err(format!("cyclic Simplex dependency at {scope}/{name}"));
    }
    Ok(sorted)
}
