mod search;

pub use search::Search;

use super::environment::Environment;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub struct Execution {
    pub environment: Environment,
    root: PathBuf,
    tools: BTreeMap<String, Tool>,
    pinned: BTreeSet<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub path: PathBuf,
    pub digest: String,
}

impl Tool {
    pub fn at(path: PathBuf) -> Result<Self, String> {
        let digest = fingerprint(&path)?;
        Ok(Self { path, digest })
    }
}

impl Execution {
    pub fn new(environment: Environment, programs: &[String], root: &Path) -> Result<Self, String> {
        Self::pinned(environment, programs, root, &BTreeMap::new())
    }

    pub fn pinned(
        environment: Environment,
        programs: &[String],
        root: &Path,
        bindings: &BTreeMap<String, Tool>,
    ) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("cannot resolve execution root: {error}"))?;
        let mut tools = BTreeMap::new();
        let mut pinned = BTreeSet::new();
        let search = environment.search(&root)?;
        for program in programs.iter().chain(environment.tools.values()) {
            let tool = if let Some(tool) = bindings.get(program) {
                if !tool.path.is_absolute() || fingerprint(&tool.path)? != tool.digest {
                    return Err(format!("invalid pinned tool {program}"));
                }
                pinned.insert(program.clone());
                tool.clone()
            } else {
                Tool::at(search.resolve(program)?)?
            };
            tools.insert(program.clone(), tool);
        }
        for (key, program) in &environment.tools {
            let supplied = environment.get(key).unwrap_or(program);
            if supplied != program && Path::new(supplied) != tools[program].path {
                return Err(format!(
                    "execution input {key} differs from its resolved tool"
                ));
            }
        }
        Ok(Self {
            environment,
            root,
            tools,
            pinned,
        })
    }

    pub fn evidence(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(&(self.environment.evidence(), &self.tools, mechanism()))
            .map_err(|error| format!("cannot encode execution evidence: {error}"))
    }

    pub fn output(&self, argv: &[String]) -> Result<Output, String> {
        let (program, args) = argv
            .split_first()
            .ok_or_else(|| "execution requires a program".to_string())?;
        let mut command = self.command(program)?;
        command.args(args);
        super::process::capture(command, super::process::LIMIT)
    }

    pub fn seal(&self, seat: &str) -> Result<Output, String> {
        let mut command = self.command("simplex")?;
        command.args(["seal", seat]);
        super::process::bounded(command, super::process::LIMIT, 1024 * 1024)
    }

    pub fn command(&self, program: &str) -> Result<Command, String> {
        self.verify()?;
        let tool = self
            .tools
            .get(program)
            .ok_or_else(|| format!("execution has no resolved tool {program}"))?;
        let mut command = Command::new(&tool.path);
        self.environment.apply(&mut command);
        radicula_git::detach(&mut command);
        for (key, program) in &self.environment.tools {
            command.env(key, &self.tools[program].path);
        }
        command.current_dir(&self.root);
        Ok(command)
    }

    pub fn tools(&self) -> Result<BTreeMap<String, Tool>, String> {
        self.verify()?;
        Ok(self.tools.clone())
    }

    pub fn imprint(&self) -> Result<String, String> {
        let body = serde_json::to_vec(&self.environment.evidence())
            .map_err(|error| format!("cannot encode execution environment: {error}"))?;
        Ok(format!("{:x}", Sha256::digest(body)))
    }

    pub fn verify(&self) -> Result<(), String> {
        let search = self.environment.search(&self.root)?;
        for (name, tool) in &self.tools {
            if (!self.pinned.contains(name) && search.resolve(name)? != tool.path)
                || fingerprint(&tool.path)? != tool.digest
            {
                return Err(format!("resolved tool {name} changed before execution"));
            }
        }
        Ok(())
    }
}

pub(crate) fn fingerprint(path: &Path) -> Result<String, String> {
    radicula_process::Tool::at(path.to_path_buf())
        .map(|tool| tool.digest)
        .map_err(|error| format!("cannot read resolved tool {}: {error}", path.display()))
}

fn mechanism() -> serde_json::Value {
    serde_json::json!({
        "schema": "plumb.execution/v2",
        "git": {"policy": radicula_git::POLICY, "variables": radicula_git::LOCAL},
        "probe": {
            "engine": "radicula-process",
            "stdin": "null",
            "stderr": "null",
            "output": super::process::OUTPUT,
            "millis": super::process::LIMIT.as_millis(),
        },
    })
}
