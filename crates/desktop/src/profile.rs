use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuntimeProfile {
    // Tests exercise both profiles regardless of the compiled desktop feature.
    #[cfg_attr(feature = "dev-local-provider", allow(dead_code))]
    Cloud,
    #[cfg_attr(not(feature = "dev-local-provider"), allow(dead_code))]
    LocalDevelopment,
}

impl RuntimeProfile {
    pub(crate) fn current() -> Self {
        #[cfg(feature = "dev-local-provider")]
        {
            Self::LocalDevelopment
        }
        #[cfg(not(feature = "dev-local-provider"))]
        {
            Self::Cloud
        }
    }

    pub(crate) fn data_dir(self) -> PathBuf {
        data_dir_from_root(self, data_root())
    }

    pub(crate) fn config_path(self) -> PathBuf {
        config_dir_from_root(self, config_root()).join("config.toml")
    }

    fn directory_name(self) -> &'static str {
        match self {
            Self::Cloud => cloud_directory_name(),
            Self::LocalDevelopment => development_directory_name(),
        }
    }

    fn fallback_directory_name(self) -> &'static str {
        match self {
            Self::Cloud => "unifs",
            Self::LocalDevelopment => "unifs-dev",
        }
    }
}

pub(crate) fn data_dir_from_root(profile: RuntimeProfile, root: Option<PathBuf>) -> PathBuf {
    match root {
        Some(root) => root.join(profile.directory_name()),
        None => std::env::temp_dir().join(profile.fallback_directory_name()),
    }
}

pub(crate) fn config_dir_from_root(profile: RuntimeProfile, root: Option<PathBuf>) -> PathBuf {
    match root {
        Some(root) => root.join(profile.directory_name()),
        None => PathBuf::from(profile.fallback_directory_name()),
    }
}

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn non_empty_env(name: &str) -> Option<PathBuf> {
    env(name).filter(|value| !value.as_os_str().is_empty())
}

fn data_root() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env("LOCALAPPDATA").or_else(|| env("APPDATA"))
    }
    #[cfg(target_os = "macos")]
    {
        env("HOME").map(|home| home.join("Library/Application Support"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        non_empty_env("XDG_DATA_HOME").or_else(|| env("HOME").map(|home| home.join(".local/share")))
    }
}

fn config_root() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env("APPDATA")
    }
    #[cfg(target_os = "macos")]
    {
        env("HOME").map(|home| home.join("Library/Application Support"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        non_empty_env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|home| home.join(".config")))
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn cloud_directory_name() -> &'static str {
    "Unifs"
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn cloud_directory_name() -> &'static str {
    "unifs"
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn development_directory_name() -> &'static str {
    "UnifsDev"
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn development_directory_name() -> &'static str {
    "unifs-dev"
}

#[cfg(test)]
mod tests;
