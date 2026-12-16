use super::parcel::{Parcel, Plan, Receipt, Snapshot};
use super::transport::{
    Carrier, MARKER,
    record::Hint,
    target::{NAMES, Target},
};
use crate::command::guard::precommit::cargo::Lease;
use copy::Copy;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Inspect,
    Restore { fetch: bool },
    Save,
}

pub(super) struct Transfer<'a> {
    pub root: &'a Path,
    pub home: &'a Path,
    pub context: Option<&'a Carrier>,
    pub parcel: &'a Path,
    pub family: &'a str,
    pub identity: &'a str,
    pub cargo: bool,
    pub specs: bool,
}

impl Transfer<'_> {
    pub fn run(&self, action: Action) -> Result<Receipt, String> {
        let parent = self
            .parcel
            .parent()
            .ok_or("compilation parcel has no parent")?;
        if let Ok(metadata) = std::fs::symlink_metadata(parent)
            && (!metadata.is_dir() || metadata.file_type().is_symlink())
        {
            return Err("compilation transport refuses a foreign slot".into());
        }
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let lease = super::lease(parent)?;
        radicula_lock::lock(&lease, radicula_lock::Mode::Exclusive)
            .map_err(|error| error.to_string())?;
        match action {
            Action::Inspect => Ok(Receipt::default()),
            Action::Save => crate::diagnostic::measure("material.save", || self.save()),
            Action::Restore { fetch } => {
                crate::diagnostic::measure("material.restore", || self.fetch(fetch))
            }
        }
    }

    fn fetch(&self, fetch: bool) -> Result<Receipt, String> {
        let receipt = self.restore()?;
        let satisfied = if self.cargo {
            receipt.cargo
        } else {
            receipt.specs
        };
        if satisfied || !fetch {
            return Ok(receipt);
        }
        let budget = budget::budget()?;
        let pages = scan::pages()?;
        match crate::diagnostic::measure("material.lookup", || {
            super::transport::provider::fetch(&super::transport::provider::Lookup {
                root: self.root,
                target: self.parcel,
                family: self.family,
                exact: self.identity,
                budget,
                pages,
            })
        }) {
            Ok(true) => self.restore(),
            Ok(false) => Ok(receipt),
            Err(error) => Ok(Self::fallback(error, receipt)),
        }
    }

    fn fallback(error: String, receipt: Receipt) -> Receipt {
        if error.contains("exceeded its") && error.contains("budget") {
            crate::diagnostic::event(
                "material.lookup.budget",
                || serde_json::json!({"reason":"exceeded","error":error}),
            );
        }
        eprintln!("guard material: heat source unavailable; compiling normally: {error}");
        receipt
    }

    fn save(&self) -> Result<Receipt, String> {
        self.pack(native::skip()?)
    }

    fn pack(&self, skip: Option<native::Skip>) -> Result<Receipt, String> {
        let lease = self.cargo.then(|| Lease::new(self.root)).transpose()?;
        let (cargo, compiler, timing) = if let Some(lease) = lease.as_ref() {
            let reason = match self.context {
                None => Some("context-missing"),
                Some(_) if skip.is_some() => Some("skipped"),
                Some(context) => match Hint::refusal(&lease.root, context)? {
                    None if Target(&lease.root).seal()?.links != 0 => Some("links"),
                    refusal => refusal,
                },
            };
            crate::diagnostic::event(
                "material.native",
                || serde_json::json!({"packed":reason.is_none(),"reason":reason}),
            );
            let cargo = reason.is_none().then(|| lease.root.clone());
            if let Some(skip) = skip.filter(|_| self.context.is_some()) {
                skip.report();
            }
            let compiler = self.home.join("cache/compiler");
            let compiler = (compiler.is_dir() && std::env::var_os("SCCACHE_DIR").is_none())
                .then_some(compiler);
            let timing = Some(self.timing()).filter(|path| path.is_dir());
            (cargo, compiler, timing)
        } else {
            (None, None, None)
        };
        let specs = self
            .specs
            .then(|| plumb::specs::home().ok())
            .flatten()
            .filter(|path| path.is_dir());
        let receipt = Parcel(self.parcel).write(Plan {
            identity: self.identity.into(),
            cargo,
            compiler,
            timing,
            specs,
        })?;
        drop(lease);
        Ok(receipt)
    }

    fn restore(&self) -> Result<Receipt, String> {
        let snapshot = match crate::diagnostic::measure("material.verify", || {
            Parcel(self.parcel).read(self.family)
        }) {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => {
                crate::diagnostic::event(
                    "material.absent",
                    || serde_json::json!({"reason":"parcel-missing"}),
                );
                return Ok(Receipt::default());
            }
            Err(error) => {
                crate::diagnostic::event(
                    "material.rejected",
                    || serde_json::json!({"reason":"parcel-invalid"}),
                );
                eprintln!("guard material: rejected parcel; compiling normally: {error}");
                return Ok(Receipt::default());
            }
        };
        let (cargo, compiler) = if self.cargo {
            let lease = Lease::new(self.root)?;
            let cargo = if snapshot.manifest.identity == self.identity {
                crate::diagnostic::measure("material.native", || self.native(&snapshot, &lease))?
            } else {
                crate::diagnostic::event(
                    "material.foreign",
                    || serde_json::json!({"producer":"other","cargo":snapshot.manifest.cargo}),
                );
                eprintln!(
                    "guard material: parcel from another producer; reusing compiler material only"
                );
                false
            };
            let compiler = if snapshot.manifest.compiler {
                Copy {
                    source: snapshot.root.path().join("compiler"),
                    target: self.home.join("cache/compiler"),
                }
                .merge()?
                    != 0
            } else {
                false
            };
            if snapshot.manifest.timing {
                self.learn(&snapshot.root.path().join("timing"));
            }
            (cargo, compiler)
        } else {
            (false, false)
        };
        let specs = if self.specs && snapshot.manifest.specs {
            specs::restore(&snapshot.root.path().join("specs"))?
        } else {
            false
        };
        Ok(Receipt {
            cargo,
            compiler,
            specs,
        })
    }

    fn timing(&self) -> PathBuf {
        self.home.join("state/guard/test")
    }

    fn learn(&self, source: &Path) {
        let copy = Copy {
            source: source.to_path_buf(),
            target: self.timing(),
        };
        let (files, error) = match copy.merge() {
            Ok(files) => (files, None),
            Err(error) => (0, Some(error)),
        };
        crate::diagnostic::event(
            "material.timing",
            || serde_json::json!({"files":files,"error":error}),
        );
        if let Some(error) = error {
            eprintln!("guard material: test timing history not restored: {error}");
        }
    }

    fn native(&self, snapshot: &Snapshot, lease: &Lease) -> Result<bool, String> {
        let Some(context) = self.context else {
            return Ok(false);
        };
        if !snapshot.manifest.cargo {
            return Ok(false);
        }
        let source = snapshot.root.path().join("cargo");
        let valid = Hint::ready(&source, context).unwrap_or(false);
        if !valid {
            eprintln!("guard material: rejected native Cargo snapshot; compiling normally");
            return Ok(false);
        }
        if !Target(&lease.root).supported()? {
            return Err("native Cargo transport refuses an unsupported existing cache".into());
        }
        Hint::read(&lease.root)?;
        plumb::replace::write(&lease.root.join(MARKER), b"{\"ready\":false}")
            .map_err(|error| error.to_string())?;
        Target(&lease.root).reset()?;
        for name in NAMES.into_iter().chain([MARKER]) {
            let path = source.join(name);
            if path.exists() {
                let target = lease.root.join(name);
                if target.exists() {
                    std::fs::remove_file(&target).map_err(|error| error.to_string())?;
                }
                std::fs::rename(&path, target).map_err(|error| error.to_string())?;
            }
        }
        Ok(true)
    }
}

pub(in crate::command::cache) mod budget;
mod copy;
#[cfg(test)]
mod layout;
#[cfg(test)]
mod learned;
mod native;
pub(in crate::command::cache) mod scan;
mod specs;
#[cfg(test)]
mod tests;
pub(in crate::command::cache) mod watch;
