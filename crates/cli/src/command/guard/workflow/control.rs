use crate::judge::depot::Control;
use plumb::config::Tool;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Error, Read};
use std::path::Path;

#[derive(Deserialize)]
struct Seal {
    artifacts: BTreeMap<String, Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    name: String,
    sha256: String,
    size: u64,
    url: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
struct Receipt {
    product: String,
    #[serde(rename = "releaseVersion")]
    version: String,
    #[serde(rename = "archiveSha256")]
    archive: String,
    #[serde(rename = "binarySha256")]
    binary: String,
}

fn resolve(control: &Control) -> Result<Tool, String> {
    install(control).map_err(|error| {
        format!(
            "cannot verify {} at {}: {error}",
            control.tool(),
            control.url()
        )
    })
}

fn install(control: &Control) -> io::Result<Tool> {
    let tool = control.tool();
    let version = control.version();
    let bytes = control.seal().map_err(Error::other)?;
    let seal: Seal = serde_json::from_slice(&bytes)?;
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64",
        ("macos", "aarch64") => "darwin-arm64",
        ("windows", "x86_64") => "windows-x64",
        _ => return Err(Error::other("unsupported control platform")),
    };
    let archive = seal
        .artifacts
        .get(platform)
        .ok_or_else(|| Error::other(format!("missing {platform} artifact")))?;
    let suffix = if cfg!(windows) { ".zip" } else { ".tar.gz" };
    if !archive.name.starts_with(&format!("{tool}-"))
        || !archive.name.ends_with(suffix)
        || !crate::judge::depot::valid(&archive.sha256)
    {
        return Err(Error::other(format!(
            "invalid {platform} artifact name or SHA-256"
        )));
    }

    let home = crate::command::cache::home().map_err(Error::other)?;
    let root = std::path::absolute(home)?.join("control");
    directory(&root)?;
    let parent = root.join(tool);
    directory(&parent)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(parent.join(format!("{version}.lock")))?;
    radicula_lock::lock(&lock, radicula_lock::Mode::Exclusive).map_err(Error::other)?;

    let target = parent.join(version);
    let name = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
    let binary = target.join(&name);
    let receipt = |digest| Receipt {
        product: tool.into(),
        version: version.into(),
        archive: archive.sha256.clone(),
        binary: digest,
    };
    if target.try_exists()? {
        let record = target.join("receipt.json");
        if !target.symlink_metadata()?.is_dir()
            || !record.symlink_metadata()?.is_file()
            || !binary.symlink_metadata()?.is_file()
        {
            return Err(Error::other("invalid control cache entry"));
        }
        let saved: Receipt = serde_json::from_slice(&fs::read(record)?)?;
        let cached = Tool::at(binary).map_err(Error::other)?;
        if saved != receipt(cached.digest.clone()) {
            return Err(Error::other(
                "cached binary or archive SHA-256 differs from receipt",
            ));
        }
        return Ok(cached);
    }
    let bytes = Control::fetch(&archive.url)
        .map_err(|error| Error::other(format!("{}: {error}", archive.url)))?;
    if plumb::depot::sha(&bytes) != archive.sha256 || bytes.len() as u64 != archive.size {
        return Err(Error::other(format!(
            "archive SHA-256 or size mismatch at {}",
            archive.url
        )));
    }

    let stage = tempfile::tempdir_in(&parent)?;
    let path = stage.path().join(&name);
    extract(&bytes, &name, &path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    }
    let digest = Tool::at(path).map_err(Error::other)?.digest;
    fs::write(
        stage.path().join("receipt.json"),
        serde_json::to_vec(&receipt(digest.clone()))?,
    )?;
    fs::rename(stage.path(), target)?;
    Ok(Tool {
        path: binary,
        digest,
    })
}

fn directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    if !path.symlink_metadata()?.is_dir() {
        return Err(Error::other(format!(
            "invalid control directory {}",
            path.display()
        )));
    }
    Ok(())
}

fn extract(bytes: &[u8], name: &str, path: &Path) -> io::Result<()> {
    let write = |reader: &mut dyn Read| {
        let mut file = File::create_new(path)?;
        io::copy(reader, &mut file)?;
        Ok::<_, Error>(())
    };
    if cfg!(windows) {
        let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes))?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            if entry.name() == name && entry.is_file() && !entry.is_symlink() {
                write(&mut entry)?;
            }
        }
    } else {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
        for entry in archive.entries()? {
            let mut entry = entry?;
            if entry.path()?.as_ref() == Path::new(name) && entry.header().entry_type().is_file() {
                write(&mut entry)?;
            }
        }
    }
    if !path.is_file() {
        return Err(Error::other(format!("archive lacks regular {name}")));
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Controls {
    enabled: bool,
    base: Option<String>,
    pub(crate) channels: Vec<Control>,
    tools: std::collections::BTreeMap<String, plumb::config::Tool>,
}

impl Controls {
    pub(crate) fn capture(full: bool) -> Result<Self, String> {
        let base = super::super::runtime::value("PLUMB_CONTROL_AUTHORITY")?;
        let stable = crate::judge::depot::stable()?;
        let mut controls = Self {
            enabled: full || stable || base.is_some(),
            base,
            ..Self::default()
        };
        if stable {
            controls.pin()?;
        }
        Ok(controls)
    }

    fn pin(&mut self) -> Result<(), String> {
        if self.channels.is_empty() {
            self.channels
                .push(Control::snapshot("plumb", self.base.as_deref())?);
        }
        Ok(())
    }

    pub(crate) fn require(
        &mut self,
        name: &str,
        search: &plumb::config::Search,
    ) -> Result<(), String> {
        if !self.enabled || self.tools.contains_key(name) {
            return Ok(());
        }
        let Some(floor) = crate::catalog::set::rules()?.minimum.get(name) else {
            return Ok(());
        };
        self.pin()?;
        if let Ok(path) = search.resolve(name)
            && probe(&path, name).is_some_and(|found| found >= *floor)
        {
            self.tools.insert(name.into(), Tool::at(path)?);
            return Ok(());
        }
        let channel = Control::snapshot(name, self.base.as_deref())?;
        let offered = crate::catalog::set::stable(channel.version());
        if offered.is_none_or(|found| found < *floor) {
            return Err(format!(
                "{name} stable {} is below minimum v{floor}",
                channel.version()
            ));
        }
        let tool = resolve(&channel)?;
        self.tools.insert(name.into(), tool);
        Ok(())
    }

    pub(crate) fn bindings(
        &mut self,
        programs: &[String],
        search: &plumb::config::Search,
    ) -> Result<&std::collections::BTreeMap<String, plumb::config::Tool>, String> {
        for program in programs {
            self.require(program, search)?;
        }
        Ok(&self.tools)
    }
}

fn probe(path: &Path, name: &str) -> Option<semver::Version> {
    let output = plumb::config::detached(path)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&output.stdout).ok()?;
    let line = text.lines().next()?;
    let rest = line.strip_prefix(&format!("{name} "))?;
    let token = rest.split(['@', ' ', '\t']).next()?;
    crate::catalog::set::stable(token)
}
