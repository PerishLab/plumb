use std::path::{Path, PathBuf};

pub(super) struct Copy {
    pub source: PathBuf,
    pub target: PathBuf,
}

impl Copy {
    pub fn merge(&self) -> Result<u64, String> {
        if let Ok(metadata) = std::fs::symlink_metadata(&self.target)
            && (!metadata.is_dir() || metadata.file_type().is_symlink())
        {
            return Err("compiler transport refuses a foreign directory".into());
        }
        std::fs::create_dir_all(&self.target).map_err(|error| error.to_string())?;
        let mut files = 0;
        for entry in std::fs::read_dir(&self.source).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let source = entry.path();
            let target = self.target.join(entry.file_name());
            let metadata = entry.file_type().map_err(|error| error.to_string())?;
            if metadata.is_dir() {
                files += Copy { source, target }.merge()?;
            } else if metadata.is_file() {
                files += self.file(&source, &target)?;
            } else {
                return Err("compiler transport contains an unsupported file".into());
            }
        }
        Ok(files)
    }

    fn file(&self, source: &Path, target: &Path) -> Result<u64, String> {
        if let Ok(metadata) = std::fs::symlink_metadata(target) {
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err("compiler transport refuses a foreign entry".into());
            }
            return Ok(0);
        }
        match std::fs::hard_link(source, target) {
            Ok(()) => return Ok(1),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(0),
            Err(_) => {}
        }
        let mut file =
            tempfile::NamedTempFile::new_in(&self.target).map_err(|error| error.to_string())?;
        let mut input = std::fs::File::open(source).map_err(|error| error.to_string())?;
        std::io::copy(&mut input, &mut file).map_err(|error| error.to_string())?;
        match file.persist_noclobber(target) {
            Ok(_) => Ok(1),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(0),
            Err(error) => Err(error.error.to_string()),
        }
    }
}
