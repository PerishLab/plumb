use super::super::{
    Fault, Read, Result,
    wire::{LIMIT, Wire},
};
use crate::depot::v3::{Entry, Manifest};
use std::thread;

pub(super) fn verify(reader: &impl Read, manifest: &Manifest, base: &str) -> Result<()> {
    let check = |object: &Entry, raw: Vec<u8>| {
        manifest
            .verify(&object.path, &raw, object.executable)
            .map_err(Fault::refused)
    };
    for group in manifest.objects.chunks(3) {
        Wire::require(
            group.iter().all(|object| object.size <= LIMIT as u64),
            "scene object exceeds bounds",
        )?;
        if let Some(shared) = reader.parallel() {
            for (object, result) in group.iter().zip(batch(shared, base, group)) {
                check(object, result?)?;
            }
        } else {
            for object in group {
                check(object, read(reader, base, object)?)?;
            }
        }
    }
    Ok(())
}

fn read(reader: &dyn Read, base: &str, object: &Entry) -> Result<Vec<u8>> {
    reader.bytes(
        &format!("{base}objects/{}", object.path),
        object.size as usize,
    )
}

fn batch(reader: &(dyn Read + Sync), base: &str, group: &[Entry]) -> Vec<Result<Vec<u8>>> {
    thread::scope(|scope| {
        let mut tasks = Vec::with_capacity(group.len());
        for object in group {
            tasks.push(
                thread::Builder::new().spawn_scoped(scope, move || read(reader, base, object)),
            );
        }
        tasks
            .into_iter()
            .map(|task| {
                let task = task.map_err(|_| Fault::unknown("cannot start scene read"))?;
                task.join()
                    .map_err(|_| Fault::unknown("scene read panicked"))?
            })
            .collect()
    })
}
