mod declare;
mod parse;
mod path;
mod read;

use std::path::{Path, PathBuf};

pub use declare::{Arguments, Declared, DeclaredPartial, Inputs};

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Instance {
    pub schema: &'static str,
    pub id: String,
    pub source: Source,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Source {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}
pub fn current() -> Result<Instance, String> {
    select(None)
}
pub fn select(argument: Option<&str>) -> Result<Instance, String> {
    let file = declare::file();
    evaluate(
        argument,
        file.as_deref(),
        &crate::config::value,
        path::current,
    )
}
pub fn resolve(inputs: &Inputs<'_>) -> Result<Instance, String> {
    evaluate(inputs.argument, inputs.file, inputs.get, || {
        Ok(inputs.host.to_path_buf())
    })
}

fn evaluate(
    argument: Option<&str>,
    file: Option<&Path>,
    get: &dyn Fn(&str) -> Option<String>,
    host: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<Instance, String> {
    if let Some((source, id)) = declare::layer(argument, file, get)? {
        return Ok(Instance {
            schema: SCHEMA,
            id,
            source,
        });
    }
    read(&host()?)
}

pub fn read(path: &Path) -> Result<Instance, String> {
    Ok(Instance {
        schema: SCHEMA,
        id: parse(&read::public(path)?)?,
        source: Source {
            kind: "ssh-host-key",
            path: Some(path.to_path_buf()),
        },
    })
}

pub fn parse(public: &[u8]) -> Result<String, String> {
    parse::identity(public)
}

const SCHEMA: &str = "plumb.instance/v1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plumb.toml");
        let missing = |_: &str| None;
        let absent = || -> Result<PathBuf, String> {
            Err("host path must not be queried when declared".into())
        };

        let argued = evaluate(Some("argued"), Some(&file), &missing, absent).unwrap();
        assert_eq!(argued.id, "argued");
        assert_eq!(argued.source.kind, "argument");

        let enved = evaluate(
            None,
            Some(&file),
            &|key| (key == "PLUMB_INSTANCE_ID").then(|| "enved".into()),
            absent,
        )
        .unwrap();
        assert_eq!(enved.id, "enved");
        assert_eq!(enved.source.kind, "environment");

        std::fs::write(&file, "instance_id = \"filed\"\n").unwrap();
        let filed = evaluate(None, Some(&file), &missing, absent).unwrap();
        assert_eq!(filed.id, "filed");
        assert_eq!(filed.source.kind, "configuration");
        assert_eq!(filed.source.path.as_deref(), Some(file.as_path()));

        let invalid = evaluate(Some(""), Some(&file), &missing, absent).unwrap_err();
        assert!(invalid.contains("--instance-id"), "{invalid}");

        std::fs::remove_file(&file).unwrap();
        let fallback = evaluate(None, Some(&file), &missing, || {
            Err("cannot locate OS ProgramData for the SSH host public key".into())
        })
        .unwrap_err();
        assert!(fallback.contains("ProgramData"), "{fallback}");
    }
}
