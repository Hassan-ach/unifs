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
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(any(target_os = "windows", target_os = "macos")) {
            "C:/profile-root"
        } else {
            "/tmp/profile-root"
        })
    }

    fn expected_cloud_name() -> &'static str {
        if cfg!(any(target_os = "windows", target_os = "macos")) {
            "Unifs"
        } else {
            "unifs"
        }
    }

    fn expected_development_name() -> &'static str {
        if cfg!(any(target_os = "windows", target_os = "macos")) {
            "UnifsDev"
        } else {
            "unifs-dev"
        }
    }

    #[test]
    fn cloud_data_directory_keeps_the_existing_directory_name() {
        let actual = data_dir_from_root(RuntimeProfile::Cloud, Some(root()));

        assert_eq!(actual, root().join(expected_cloud_name()));
    }

    #[test]
    fn local_development_data_directory_is_separate_from_cloud_data_directory() {
        let cloud = data_dir_from_root(RuntimeProfile::Cloud, Some(root()));
        let development = data_dir_from_root(RuntimeProfile::LocalDevelopment, Some(root()));

        assert_ne!(cloud, development);
        assert_eq!(development, root().join(expected_development_name()));
    }

    #[test]
    fn local_development_config_directory_is_separate_from_cloud_config_directory() {
        let cloud = config_dir_from_root(RuntimeProfile::Cloud, Some(root()));
        let development = config_dir_from_root(RuntimeProfile::LocalDevelopment, Some(root()));

        assert_ne!(cloud, development);
        assert_eq!(development, root().join(expected_development_name()));
    }

    #[test]
    fn missing_roots_use_isolated_fallback_directories() {
        let cloud_data = data_dir_from_root(RuntimeProfile::Cloud, None);
        let development_data = data_dir_from_root(RuntimeProfile::LocalDevelopment, None);
        let cloud_config = config_dir_from_root(RuntimeProfile::Cloud, None);
        let development_config = config_dir_from_root(RuntimeProfile::LocalDevelopment, None);

        assert_ne!(cloud_data, development_data);
        assert_ne!(cloud_config, development_config);
        assert_eq!(cloud_data, std::env::temp_dir().join("unifs"));
        assert_eq!(development_data, std::env::temp_dir().join("unifs-dev"));
        assert_eq!(cloud_config, PathBuf::from("unifs"));
        assert_eq!(development_config, PathBuf::from("unifs-dev"));
    }

    #[test]
    fn cloud_config_path_stays_compatible_with_the_app_config_loader() {
        assert_eq!(RuntimeProfile::Cloud.config_path(), app::config_path());
    }

    #[cfg(feature = "dev-local-provider")]
    #[test]
    fn the_dev_feature_uses_the_development_paths() {
        let profile = RuntimeProfile::current();

        assert_eq!(profile.config_path(), RuntimeProfile::LocalDevelopment.config_path());
        assert_eq!(profile.data_dir(), RuntimeProfile::LocalDevelopment.data_dir());
        assert_ne!(profile.config_path(), RuntimeProfile::Cloud.config_path());
        assert_ne!(profile.data_dir(), RuntimeProfile::Cloud.data_dir());
    }

    #[cfg(not(feature = "dev-local-provider"))]
    #[test]
    fn a_normal_build_uses_the_cloud_paths() {
        let profile = RuntimeProfile::current();

        assert_eq!(profile.config_path(), RuntimeProfile::Cloud.config_path());
        assert_eq!(profile.data_dir(), RuntimeProfile::Cloud.data_dir());
        assert_ne!(profile.config_path(), RuntimeProfile::LocalDevelopment.config_path());
        assert_ne!(profile.data_dir(), RuntimeProfile::LocalDevelopment.data_dir());
    }

    #[cfg(feature = "dev-local-provider")]
    #[test]
    fn the_dev_feature_selects_the_local_development_profile() {
        assert_eq!(RuntimeProfile::current(), RuntimeProfile::LocalDevelopment);
    }

    #[cfg(not(feature = "dev-local-provider"))]
    #[test]
    fn a_normal_build_selects_the_cloud_profile() {
        assert_eq!(RuntimeProfile::current(), RuntimeProfile::Cloud);
    }
}
