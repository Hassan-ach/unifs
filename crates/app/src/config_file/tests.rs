use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn temp_path(text: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "unifs-config-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&directory).expect("directory");
    let path = directory.join("config.toml");
    std::fs::write(&path, text).expect("write");
    path
}

#[test]
fn a_missing_file_uses_defaults_without_warnings() {
    let path = std::env::temp_dir().join("unifs-config-absent/config.toml");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.sync_poll_interval(), AppConfig::defaults().sync_poll_interval());
    assert!(loaded.gdrive.is_none());
    assert!(loaded.warnings.is_empty());
}

#[test]
fn a_valid_file_overrides_values_and_ignores_unknown_keys() {
    let path = temp_path(
        "[sync]\npoll_interval = 20000\n[transport]\npiece_size = 4096\n[future]\nunknown = 1\n",
    );
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.sync_poll_interval(), 20_000);
    assert_eq!(loaded.config.transport_piece_size(), 4_096);
    assert!(loaded.warnings.is_empty());
}

#[test]
fn the_drive_identity_is_optional() {
    let path =
        temp_path("[gdrive]\nclient_id = \"fixture-id\"\nclient_secret = \"fixture-secret\"\n");
    let loaded = load_config_from(&path);
    let drive = loaded.gdrive.expect("drive identity");
    assert_eq!(drive.client_id, "fixture-id");
    assert_eq!(drive.client_secret, "fixture-secret");

    let partial = load_config_from(&temp_path("[gdrive]\nclient_id = \"only-id\"\n"));
    assert!(partial.gdrive.is_none());

    let empty = load_config_from(&temp_path("[gdrive]\nclient_id = \"\"\nclient_secret = \"\"\n"));
    assert!(empty.gdrive.is_none());
}

#[test]
fn malformed_toml_falls_back_to_defaults_with_a_warning() {
    let path = temp_path("[sync\npoll_interval = ");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.sync_poll_interval(), AppConfig::defaults().sync_poll_interval());
    assert_eq!(loaded.warnings.len(), 1);
    assert_eq!(loaded.warnings[0].code, "support.config.parse");
    assert_eq!(loaded.warnings[0].path, path);
}

#[test]
fn an_invalid_value_falls_back_only_for_that_key() {
    let path = temp_path("[sync]\npoll_interval = 0\n[transport]\npiece_size = 4096\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.sync_poll_interval(), AppConfig::defaults().sync_poll_interval());
    assert_eq!(loaded.config.transport_piece_size(), 4_096);
    assert_eq!(loaded.warnings.len(), 1);
    assert_eq!(loaded.warnings[0].code, "support.config.out_of_range");
    assert_eq!(loaded.warnings[0].key, Some("sync.poll_interval"));
}

#[test]
fn a_backoff_base_above_the_cap_falls_back_both_keys() {
    let path = temp_path("[transport]\nbackoff_base = 90000\nbackoff_cap = 80000\n");
    let loaded = load_config_from(&path);
    assert_eq!(
        loaded.config.transport_backoff_base(),
        AppConfig::defaults().transport_backoff_base()
    );
    assert_eq!(
        loaded.config.transport_backoff_cap(),
        AppConfig::defaults().transport_backoff_cap()
    );
    assert_eq!(loaded.warnings.len(), 1);
    assert_eq!(loaded.warnings[0].code, "support.config.relation_violation");
}

#[test]
fn a_backoff_base_above_the_default_cap_falls_back_both_keys() {
    let path = temp_path("[transport]\nbackoff_base = 70000\n");
    let loaded = load_config_from(&path);
    assert_eq!(
        loaded.config.transport_backoff_base(),
        AppConfig::defaults().transport_backoff_base()
    );
    assert_eq!(
        loaded.config.transport_backoff_cap(),
        AppConfig::defaults().transport_backoff_cap()
    );
    assert_eq!(loaded.warnings[0].code, "support.config.relation_violation");
}

#[test]
fn equal_backoff_bounds_are_accepted() {
    let path = temp_path("[transport]\nbackoff_base = 70000\nbackoff_cap = 70000\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.transport_backoff_base(), 70_000);
    assert_eq!(loaded.config.transport_backoff_cap(), 70_000);
    assert!(loaded.warnings.is_empty());
}

#[test]
fn a_cap_at_least_the_base_is_accepted() {
    let path = temp_path("[transport]\nbackoff_base = 70000\nbackoff_cap = 90000\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.transport_backoff_base(), 70_000);
    assert_eq!(loaded.config.transport_backoff_cap(), 90_000);
    assert!(loaded.warnings.is_empty());
}

#[test]
fn a_wrong_value_type_falls_back_only_for_that_key() {
    let path = temp_path("[sync]\npoll_interval = \"soon\"\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.config.sync_poll_interval(), AppConfig::defaults().sync_poll_interval());
    assert_eq!(loaded.warnings[0].code, "support.config.invalid_type");
    assert_eq!(loaded.warnings[0].key, Some("sync.poll_interval"));
}

#[test]
fn a_sanitized_warning_names_the_key_without_the_value_or_path() {
    let path = temp_path("[gdrive]\nclient_id = 987654321\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.warnings.len(), 1);
    let sanitized = loaded.warnings[0].sanitized_message();
    assert_eq!(sanitized, "gdrive.client_id: support.config.invalid_type");
    assert!(!sanitized.contains("987654321"));
    assert!(!sanitized.contains(&path.display().to_string()));
}

#[test]
fn the_config_path_is_the_os_config_directory() {
    assert_eq!(config_path().file_name().and_then(|name| name.to_str()), Some("config.toml"));
}

#[test]
fn the_local_authorize_delay_defaults_to_a_few_seconds() {
    let path = std::env::temp_dir().join("unifs-config-absent/config.toml");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.local_authorize_delay_ms, 3_000);
    assert!(loaded.warnings.is_empty());
}

#[test]
fn a_configured_local_authorize_delay_is_loaded() {
    let path = temp_path("[local]\nauthorize_delay_ms = 150000\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.local_authorize_delay_ms, 150_000);
    assert!(loaded.warnings.is_empty());
}

#[test]
fn an_out_of_range_local_authorize_delay_falls_back_with_a_warning() {
    let path = temp_path("[local]\nauthorize_delay_ms = 7200000\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.local_authorize_delay_ms, 3_000);
    assert_eq!(loaded.warnings.len(), 1);
    assert_eq!(loaded.warnings[0].code, "support.config.out_of_range");
    assert_eq!(loaded.warnings[0].key, Some("local.authorize_delay_ms"));

    let negative = temp_path("[local]\nauthorize_delay_ms = -1\n");
    let loaded = load_config_from(&negative);
    assert_eq!(loaded.local_authorize_delay_ms, 3_000);
    assert_eq!(loaded.warnings[0].code, "support.config.out_of_range");
}

#[test]
fn a_wrong_type_local_authorize_delay_falls_back_with_a_warning() {
    let path = temp_path("[local]\nauthorize_delay_ms = \"soon\"\n");
    let loaded = load_config_from(&path);
    assert_eq!(loaded.local_authorize_delay_ms, 3_000);
    assert_eq!(loaded.warnings.len(), 1);
    assert_eq!(loaded.warnings[0].code, "support.config.invalid_type");
    assert_eq!(loaded.warnings[0].key, Some("local.authorize_delay_ms"));
}
