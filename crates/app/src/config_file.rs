use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use provider_gdrive::GDriveConfig;
use support::{build_config, AppConfig, ConfigValue};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigWarning {
    pub path: PathBuf,
    pub key: Option<&'static str>,
    pub code: &'static str,
}

impl ConfigWarning {
    pub fn message(&self) -> String {
        match self.key {
            Some(key) => {
                format!("{}: {} for {key}", self.path.display(), self.code)
            }
            None => format!("{}: {}", self.path.display(), self.code),
        }
    }
}

pub struct LoadedConfig {
    pub config: AppConfig,
    pub gdrive: Option<GDriveConfig>,
    pub local_authorize_delay_ms: u64,
    pub warnings: Vec<ConfigWarning>,
}

const LOCAL_AUTHORIZE_DELAY_DEFAULT_MS: u64 = 3_000;
const LOCAL_AUTHORIZE_DELAY_MAX_MS: u64 = 3_600_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    U32,
    U64,
    I32,
}

const KEYS: &[(&str, ValueKind)] = &[
    ("argon2.memory_kib", ValueKind::U32),
    ("argon2.iterations", ValueKind::U32),
    ("argon2.parallelism", ValueKind::U32),
    ("container.segment_size", ValueKind::U32),
    ("transport.piece_size", ValueKind::U32),
    ("transport.concurrency_per_account", ValueKind::U32),
    ("transport.max_retries", ValueKind::U32),
    ("transport.backoff_base", ValueKind::U64),
    ("transport.backoff_cap", ValueKind::U64),
    ("placement.headroom", ValueKind::U64),
    ("sync.poll_interval", ValueKind::U64),
    ("orphan.safety_window", ValueKind::U64),
    ("compaction.max_records", ValueKind::U32),
    ("compaction.max_age", ValueKind::U64),
    ("compaction.keep_snapshots", ValueKind::U32),
    ("compression.zstd_level", ValueKind::I32),
    ("thumbnail.max_edge", ValueKind::U32),
    ("bus.progress_max_rate", ValueKind::U32),
    ("vault.decode_limit_bytes", ValueKind::U64),
    ("vault.object_limit_bytes", ValueKind::U64),
];

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

fn config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Unifs");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Unifs");
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("unifs");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config/unifs");
        }
    }
    PathBuf::from("unifs")
}

pub fn load_config() -> LoadedConfig {
    load_config_from(&config_path())
}

pub fn load_config_from(path: &Path) -> LoadedConfig {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return LoadedConfig {
                config: AppConfig::defaults(),
                gdrive: None,
                local_authorize_delay_ms: LOCAL_AUTHORIZE_DELAY_DEFAULT_MS,
                warnings: Vec::new(),
            };
        }
        Err(_) => {
            return LoadedConfig {
                config: AppConfig::defaults(),
                gdrive: None,
                local_authorize_delay_ms: LOCAL_AUTHORIZE_DELAY_DEFAULT_MS,
                warnings: vec![ConfigWarning {
                    path: path.to_path_buf(),
                    key: None,
                    code: "config.read_failed",
                }],
            };
        }
    };
    parse_config(path, &text)
}

fn parse_config(path: &Path, text: &str) -> LoadedConfig {
    let table: toml::Table = match toml::from_str(text) {
        Ok(table) => table,
        Err(_) => {
            return LoadedConfig {
                config: AppConfig::defaults(),
                gdrive: None,
                local_authorize_delay_ms: LOCAL_AUTHORIZE_DELAY_DEFAULT_MS,
                warnings: vec![ConfigWarning {
                    path: path.to_path_buf(),
                    key: None,
                    code: "support.config.parse",
                }],
            };
        }
    };
    let mut supplied: BTreeMap<String, toml::Value> = BTreeMap::new();
    flatten("", &table, &mut supplied);

    let mut warnings = Vec::new();
    let mut accepted: Vec<(String, ConfigValue)> = Vec::new();
    for (key, kind) in KEYS {
        let Some(value) = supplied.get(*key) else {
            continue;
        };
        let Some(typed) = typed_value(value, *kind) else {
            warnings.push(ConfigWarning {
                path: path.to_path_buf(),
                key: Some(key),
                code: "support.config.invalid_type",
            });
            continue;
        };
        let mut probe = accepted.clone();
        probe.push(((*key).to_owned(), typed));
        match build_config(probe) {
            Ok(_) => accepted.push(((*key).to_owned(), typed)),
            Err(error) if error.code() == "support.config.relation_violation" => {
                accepted.push(((*key).to_owned(), typed));
            }
            Err(error) => warnings.push(ConfigWarning {
                path: path.to_path_buf(),
                key: error.context().map(|context| context.key_path()),
                code: error.code(),
            }),
        }
    }
    let accepted = apply_cross_key_rules(path, accepted, &mut warnings);
    let config = match build_config(accepted) {
        Ok(config) => config,
        Err(error) => {
            warnings.push(ConfigWarning {
                path: path.to_path_buf(),
                key: error.context().map(|context| context.key_path()),
                code: error.code(),
            });
            AppConfig::defaults()
        }
    };
    let gdrive = drive_identity(path, &supplied, &mut warnings);
    let local_authorize_delay_ms = local_authorize_delay(path, &supplied, &mut warnings);
    LoadedConfig { config, gdrive, local_authorize_delay_ms, warnings }
}

fn local_authorize_delay(
    path: &Path,
    supplied: &BTreeMap<String, toml::Value>,
    warnings: &mut Vec<ConfigWarning>,
) -> u64 {
    let Some(value) = supplied.get("local.authorize_delay_ms") else {
        return LOCAL_AUTHORIZE_DELAY_DEFAULT_MS;
    };
    let out_of_range = |warnings: &mut Vec<ConfigWarning>| {
        warnings.push(ConfigWarning {
            path: path.to_path_buf(),
            key: Some("local.authorize_delay_ms"),
            code: "support.config.out_of_range",
        });
    };
    let toml::Value::Integer(number) = value else {
        warnings.push(ConfigWarning {
            path: path.to_path_buf(),
            key: Some("local.authorize_delay_ms"),
            code: "support.config.invalid_type",
        });
        return LOCAL_AUTHORIZE_DELAY_DEFAULT_MS;
    };
    let Ok(millis) = u64::try_from(*number) else {
        out_of_range(warnings);
        return LOCAL_AUTHORIZE_DELAY_DEFAULT_MS;
    };
    if millis > LOCAL_AUTHORIZE_DELAY_MAX_MS {
        out_of_range(warnings);
        return LOCAL_AUTHORIZE_DELAY_DEFAULT_MS;
    }
    millis
}

fn apply_cross_key_rules(
    path: &Path,
    mut accepted: Vec<(String, ConfigValue)>,
    warnings: &mut Vec<ConfigWarning>,
) -> Vec<(String, ConfigValue)> {
    let defaults = AppConfig::defaults();
    let base = supplied_u64(&accepted, "transport.backoff_base")
        .unwrap_or(defaults.transport_backoff_base());
    let cap = supplied_u64(&accepted, "transport.backoff_cap")
        .unwrap_or(defaults.transport_backoff_cap());
    if base > cap {
        accepted
            .retain(|(key, _)| key != "transport.backoff_base" && key != "transport.backoff_cap");
        warnings.push(ConfigWarning {
            path: path.to_path_buf(),
            key: None,
            code: "support.config.relation_violation",
        });
    }
    accepted
}

fn supplied_u64(supplied: &[(String, ConfigValue)], key: &str) -> Option<u64> {
    supplied.iter().find(|(path, _)| path == key).and_then(|(_, value)| match value {
        ConfigValue::U32(value) => Some(u64::from(*value)),
        ConfigValue::U64(value) => Some(*value),
        ConfigValue::I32(_) => None,
    })
}

fn flatten(prefix: &str, table: &toml::Table, out: &mut BTreeMap<String, toml::Value>) {
    for (key, value) in table {
        let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
        match value {
            toml::Value::Table(nested) => flatten(&path, nested, out),
            other => {
                out.insert(path, other.clone());
            }
        }
    }
}

fn typed_value(value: &toml::Value, kind: ValueKind) -> Option<ConfigValue> {
    let toml::Value::Integer(number) = value else {
        return None;
    };
    match kind {
        ValueKind::U32 => u32::try_from(*number).ok().map(ConfigValue::U32),
        ValueKind::U64 => u64::try_from(*number).ok().map(ConfigValue::U64),
        ValueKind::I32 => i32::try_from(*number).ok().map(ConfigValue::I32),
    }
}

fn drive_identity(
    path: &Path,
    supplied: &BTreeMap<String, toml::Value>,
    warnings: &mut Vec<ConfigWarning>,
) -> Option<GDriveConfig> {
    let mut read = |key: &'static str| -> Option<String> {
        match supplied.get(key) {
            None => None,
            Some(toml::Value::String(value)) => Some(value.trim().to_owned()),
            Some(_) => {
                warnings.push(ConfigWarning {
                    path: path.to_path_buf(),
                    key: Some(key),
                    code: "support.config.invalid_type",
                });
                None
            }
        }
    };
    let client_id = read("gdrive.client_id");
    let client_secret = read("gdrive.client_secret");
    match (client_id, client_secret) {
        (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => {
            Some(GDriveConfig::new(id, secret))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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

        let empty =
            load_config_from(&temp_path("[gdrive]\nclient_id = \"\"\nclient_secret = \"\"\n"));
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
}
