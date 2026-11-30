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
