use super::super::execution::Execution;
use super::{Binding, Contract, Environment};
use std::path::PathBuf;

const HOME: &str = "SIMPLEX_HOME";

const BASE: [&str; 17] = [
    "PATH",
    "HOME",
    "USERPROFILE",
    "SystemRoot",
    "SYSTEMROOT",
    "ProgramData",
    "PROGRAMDATA",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
];

struct Held {
    inherit: &'static [&'static str],
    managed: &'static [&'static str],
    reject: &'static [&'static str],
}

const NODE: [&str; 14] = [
    "NODE_OPTIONS",
    "NODE_PATH",
    "NODE_ENV",
    "NODE_EXTRA_CA_CERTS",
    "NODE_ICU_DATA",
    "NODE_PRESERVE_SYMLINKS",
    "NODE_TLS_REJECT_UNAUTHORIZED",
    "NODE_USE_ENV_PROXY",
    "NODE_USE_SYSTEM_CA",
    "NPM_CONFIG_*",
    "npm_config_*",
    "PNPM_*",
    "LD_PRELOAD",
    "DYLD_*",
];

const PNPM: Held = Held {
    inherit: &["PNPM_HOME", "NPM_CONFIG_USERCONFIG"],
    managed: &[],
    reject: &NODE,
};

const PACKAGES: Held = Held {
    inherit: &["PNPM_HOME", "NPM_CONFIG_USERCONFIG", "WHARF_PACKAGES_TOKEN"],
    managed: &[],
    reject: &NODE,
};

const PROBE: Held = Held {
    inherit: &["PLUMB_HOME", "CARGO_HOME", "RUSTUP_HOME", "LOCALAPPDATA"],
    managed: &[],
    reject: &["LD_PRELOAD", "DYLD_*"],
};

const OCI: Held = Held {
    inherit: &["DOCKER_HOST"],
    managed: &["REGCTL_CONFIG", "DOCKER_AUTH_CONFIG"],
    reject: &["DOCKER_*", "BUILDKIT_*", "BUILDX_*", "LD_PRELOAD", "DYLD_*"],
};

const REGISTRY: Held = Held {
    inherit: &[],
    managed: &["REGCTL_CONFIG", "DOCKER_AUTH_CONFIG"],
    reject: &["REGCTL_*", "LD_PRELOAD", "DYLD_*"],
};

const SIMPLEX: Held = Held {
    inherit: &[HOME],
    managed: &[],
    reject: &["SIMPLEX_*", "LD_PRELOAD", "DYLD_*"],
};

impl Environment {
    pub fn home(&self) -> Option<PathBuf> {
        self.get(HOME)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                self.get(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .filter(|value| !value.is_empty())
                    .map(|path| PathBuf::from(path).join(".simplex"))
            })
            .or_else(|| crate::config::home().map(|path| path.join("simplex")))
    }

    pub fn relocate(&mut self, home: &std::path::Path) -> Result<PathBuf, String> {
        let home = std::path::absolute(home)
            .map_err(|error| format!("cannot resolve SIMPLEX_HOME: {error}"))?;
        let value = home.to_str().ok_or("SIMPLEX_HOME path is not UTF-8")?;
        self.values.insert(HOME.into(), value.into());
        Ok(home)
    }

    pub fn simplex(&mut self) -> Result<PathBuf, String> {
        let home = self.home().ok_or("cannot resolve SIMPLEX_HOME")?;
        self.relocate(&home)
    }
}

impl Execution {
    pub fn portable<T>(&mut self, digest: impl FnOnce(&Self) -> T) -> T {
        let home = self.environment.values.remove(HOME);
        let result = digest(self);
        if let Some(home) = home {
            self.environment.values.insert(HOME.into(), home);
        }
        result
    }
}

const CARGO: Held = Held {
    inherit: &[
        "CARGO_HOME",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
        "LD_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "VCINSTALLDIR",
        "VCToolsInstallDir",
        "WindowsSdkDir",
        "WindowsSDKVersion",
        "UniversalCRTSdkDir",
        "UCRTVersion",
        "INCLUDE",
        "LIB",
        "LIBPATH",
    ],
    managed: &[
        "CARGO",
        "CARGO_TARGET_DIR",
        "CARGO_INCREMENTAL",
        "RUSTC_WRAPPER",
        "CARGO_MANIFEST_*",
        "CARGO_PKG_*",
        "CARGO_REGISTRIES_*",
        "CARGO_BIN_EXE_*",
        "CARGO_CFG_*",
        "CARGO_FEATURE_*",
        "CARGO_PRIMARY_PACKAGE",
        "CARGO_MAKEFLAGS",
        "RUST_RECURSION_COUNT",
        "RUSTUP_TOOLCHAIN_SOURCE",
    ],
    reject: &[
        "CARGO_*",
        "RUST*",
        "CC",
        "CC_*",
        "CXX",
        "CXX_*",
        "AR",
        "AR_*",
        "CFLAGS",
        "CFLAGS_*",
        "CXXFLAGS",
        "CXXFLAGS_*",
        "CPPFLAGS",
        "LDFLAGS",
        "CMAKE_*",
        "PKG_CONFIG*",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "DYLD_*",
    ],
};

impl Held {
    fn contract(&self) -> Contract {
        Contract {
            inherit: BASE
                .iter()
                .chain(self.inherit)
                .map(|name| (*name).to_string())
                .collect(),
            managed: self
                .managed
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            reject: self.reject.iter().map(|name| (*name).to_string()).collect(),
            bind: Default::default(),
        }
    }
}

pub fn contract(name: &str) -> Result<Contract, String> {
    let held = match name {
        "cargo" => &CARGO,
        "oci" => &OCI,
        "packages" => &PACKAGES,
        "pnpm" => &PNPM,
        "probe" => &PROBE,
        "registry" => &REGISTRY,
        "simplex" => &SIMPLEX,
        _ => return Err(format!("plumb runs nothing under a {name} contract")),
    };
    let mut contract = held.contract();
    if name == "cargo" && cfg!(target_os = "linux") {
        for (key, value) in [
            ("CARGO_PROFILE_DEV_DEBUG", "0"),
            ("CARGO_PROFILE_TEST_DEBUG", "0"),
            ("CARGO_PROFILE_DEV_STRIP", "debuginfo"),
            ("CARGO_PROFILE_TEST_STRIP", "debuginfo"),
        ] {
            contract
                .bind
                .insert(key.into(), Binding::Value(value.into()));
        }
    }
    Ok(contract)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplex() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("tools");
        let contract = contract("simplex").unwrap();
        let mut evidence = Vec::new();
        for name in ["first", "second"] {
            let home = root.path().join(name);
            let env = contract
                .capture([
                    ("PATH".into(), path.as_os_str().into()),
                    (HOME.into(), home.as_os_str().into()),
                ])
                .unwrap();
            let mut execution = Execution::new(env, &[], root.path()).unwrap();
            assert_eq!(execution.environment.simplex().unwrap(), home);
            evidence.push(execution.portable(Execution::evidence).unwrap());
            assert_eq!(execution.environment.get(HOME), home.to_str());
        }
        assert_eq!(evidence[0], evidence[1]);
    }

    #[test]
    fn inherited() {
        for name in [
            "cargo", "oci", "packages", "pnpm", "probe", "registry", "simplex",
        ] {
            let held = contract(name)
                .unwrap()
                .capture([("ProgramData".into(), "C:\\ProgramData".into())])
                .unwrap();
            assert_eq!(held.get("ProgramData"), Some("C:\\ProgramData"), "{name}");
        }
    }
}
