pub use super::stage::Guard;

use super::tree::Tree;
use crate::shape::layout::Held as Layout;
use crate::shape::workflow::seal::Seal;
use crate::shape::workflow::simplex::graph;
use crate::shape::workflow::simplex::{Evidence, WORKSPACE};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug)]
pub struct Bound {
    pub input: String,
    pub specs: Option<BTreeMap<String, Vec<u8>>>,
}

pub fn workspace(tree: &Tree) -> Result<bool, String> {
    let Some(text) = tree.text("simplex.toml")? else {
        return Ok(false);
    };
    let doc = text
        .parse::<toml::Table>()
        .map_err(|error| format!("simplex.toml does not parse: {error}"))?;
    if doc.get("schema").and_then(toml::Value::as_str) != Some(WORKSPACE) {
        return Err(format!(
            "simplex.toml must declare schema = \"{WORKSPACE}\""
        ));
    }
    Ok(true)
}

pub fn producer(execution: &plumb::config::Execution) -> Result<String, String> {
    let output = execution
        .output(&["simplex".into(), "--version".into()])
        .map_err(|error| format!("cannot run simplex --version: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "simplex --version failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|_| "simplex --version stdout is not UTF-8".to_string())?;
    let line = text
        .replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string();
    validate(&line)?;
    Ok(line)
}

pub fn validate(line: &str) -> Result<(), String> {
    let rest = line.strip_prefix("simplex v").ok_or_else(|| {
        format!("guard/simplex requires a stable simplex producer (simplex vX.Y.Z), got {line:?}")
    })?;
    let raw = rest.split(['@', ' ', '\t']).next().unwrap_or_default();
    let parsed = semver::Version::parse(raw).map_err(|_| {
        format!("guard/simplex requires a stable simplex producer (simplex vX.Y.Z), got {line:?}")
    })?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return Err(format!(
            "guard/simplex refuses non-stable simplex producer {line:?}"
        ));
    }
    if parsed.major == 0 && parsed.minor == 0 && parsed.patch == 0 {
        return Err(format!(
            "guard/simplex refuses unbound simplex producer {line:?}"
        ));
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct World {
    schema: &'static str,
    input: String,
    producer: String,
    seals: Vec<Seal>,
    specs: Option<Specs>,
}

#[derive(serde::Serialize)]
struct Specs {
    origin: String,
    version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    issues: Vec<Issue>,
    digest: String,
}

#[derive(serde::Serialize)]
struct Issue {
    number: u64,
    generation: String,
}

pub fn bind(
    tree: &Tree,
    input: String,
    execution: &mut plumb::config::Execution,
) -> Result<Bound, String> {
    resolve(tree, input, execution, &plumb::bucket::secure)
}

pub(crate) fn resolve(
    tree: &Tree,
    input: String,
    execution: &mut plumb::config::Execution,
    fetch: plumb::specs::Fetch<'_>,
) -> Result<Bound, String> {
    if tree
        .paths()
        .any(|path| path == "tools" || path.starts_with("tools/"))
    {
        return Err("guard/simplex forbids tools/ in simplex.workspace/v1".into());
    }
    let manifest = tree.text("plumb.toml")?;
    if let Some(text) = manifest.as_deref() {
        layout(text)?;
    }
    let home = execution.environment.simplex()?;
    let identity = producer(execution)?;
    let evidence = tree.simplex()?;
    let coords = evidence
        .external
        .into_iter()
        .map(|item| item.coordinate)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let seals = Seal::world(&home, &coords)?;
    let (specs, files) = match manifest.as_deref() {
        Some(text) => match hydrate(text, &home, fetch)? {
            Some(loaded) => (Some(loaded.specs), Some(loaded.files)),
            None => (None, None),
        },
        None => (None, None),
    };
    let world = World {
        schema: graph::SCHEMA,
        input,
        producer: identity,
        seals,
        specs,
    };
    let bytes = serde_json::to_vec(&world).map_err(|error| error.to_string())?;
    Ok(Bound {
        input: plumb::depot::sha(&bytes),
        specs: files,
    })
}

impl Tree {
    pub(crate) fn simplex(&self) -> Result<Evidence, String> {
        let locks = crate::catalog::set::rules()
            .map(|rules| rules.simplex.locks.clone())
            .unwrap_or_else(|_| BTreeSet::from(["simplex.lock".to_string()]));
        let mut entries = Vec::new();
        for path in self.paths() {
            let relevant = path == "simplex.toml"
                || path.ends_with("/simplex.toml")
                || path
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| locks.contains(name));
            if relevant {
                let body = self.text(path)?.unwrap_or_default();
                entries.push((path.to_string(), body));
            }
        }
        let evidence = Evidence::staged(&entries, &locks)?;
        if let Some(lock) = evidence.locks.first() {
            return Err(format!("guard/simplex forbids lockfile {lock}"));
        }
        if let Some(error) = evidence.invalid.first() {
            return Err(format!("guard/simplex: {error}"));
        }
        Ok(evidence)
    }

    pub fn command(&self) -> Result<Vec<String>, String> {
        let bootstrap = self.has("apps/simplex/main.sx")
            && self
                .text("plumb.toml")?
                .and_then(|text| text.parse::<toml::Table>().ok())
                .and_then(|doc| {
                    doc.get("release")
                        .and_then(|release| release.get("simplex"))
                        .and_then(|simplex| simplex.get("bootstrap"))
                        .and_then(toml::Value::as_bool)
                })
                == Some(true);
        if bootstrap {
            Ok(vec![
                "simplex".into(),
                "run".into(),
                "apps/simplex/main.sx".into(),
                "specs".into(),
                ".simplex/specs".into(),
            ])
        } else {
            Ok(vec![
                "simplex".into(),
                "specs".into(),
                ".simplex/specs".into(),
            ])
        }
    }
}

fn layout(manifest: &str) -> Result<(), String> {
    match crate::shape::layout::parse(manifest) {
        Layout::Stated(declared) => {
            if let Some(seat) = declared.seats.iter().find(|seat| seat.head() == "tools") {
                return Err(format!("guard/simplex forbids layout seat {}", seat.path));
            }
            Ok(())
        }
        Layout::Wrong(error) => Err(error),
        Layout::Absent | Layout::Outside => Ok(()),
    }
}

pub(crate) struct Loaded {
    specs: Specs,
    pub(crate) files: BTreeMap<String, Vec<u8>>,
}

pub(crate) fn hydrate(
    manifest: &str,
    home: &Path,
    fetch: plumb::specs::Fetch<'_>,
) -> Result<Option<Loaded>, String> {
    let Some(target) = plumb::specs::declare(manifest)? else {
        return Ok(None);
    };
    let cache = home.join("cache").join("specs");
    let (query, loaded) =
        plumb::specs::Session::new(&target.origin, &cache, fetch).declared(&target, &[], false)?;
    let specs = Specs {
        origin: target.origin,
        version: loaded.version,
        issues: query
            .issues
            .into_iter()
            .map(|bound| Issue {
                number: bound.number,
                generation: bound.generation,
            })
            .collect(),
        digest: loaded.digest,
    };
    Ok(Some(Loaded {
        specs,
        files: loaded.files,
    }))
}
