use std::collections::HashMap;

use tracing::level_filters::LevelFilter;
use tracing::Metadata;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::Layer;
use tracing_subscriber::Registry;

const WORKSPACE_TARGETS: &[&str] = &[
    "unifsd",
    "app",
    "credstore",
    "crypto",
    "db",
    "ipc",
    "media",
    "oauth_kit",
    "protocol",
    "provider_api",
    "provider_gdrive",
    "provider_local",
    "storage",
    "support",
    "sync",
    "testkit",
    "types",
    "ui_cli",
    "ui_nsh",
    "vault",
    "vfs",
];

const DEFAULT_LEVEL: LevelFilter = LevelFilter::INFO;

#[derive(Clone, Debug)]
struct LogConfig {
    default: LevelFilter,
    overrides: HashMap<&'static str, LevelFilter>,
}

fn workspace_root(target: &str) -> Option<&'static str> {
    let root = target.split("::").next().unwrap_or(target);
    WORKSPACE_TARGETS.iter().copied().find(|candidate| *candidate == root)
}

impl LogConfig {
    fn parse(rust_log: Option<&str>) -> Self {
        let mut config = Self { default: DEFAULT_LEVEL, overrides: HashMap::new() };
        let Some(input) = rust_log else {
            return config;
        };
        for directive in input.split(',').map(str::trim).filter(|part| !part.is_empty()) {
            match directive.split_once('=') {
                Some((target, level)) => {
                    let Ok(level) = level.trim().parse::<LevelFilter>() else {
                        continue;
                    };
                    if let Some(root) = workspace_root(target.trim()) {
                        config.overrides.insert(root, level);
                    }
                }
                None => {
                    if let Ok(level) = directive.parse::<LevelFilter>() {
                        config.default = level;
                    }
                }
            }
        }
        config
    }

    fn level_for(&self, target: &str) -> LevelFilter {
        match workspace_root(target) {
            Some(root) => self.overrides.get(root).copied().unwrap_or(self.default),
            None => LevelFilter::OFF,
        }
    }

    fn allows(&self, metadata: &Metadata<'_>) -> bool {
        self.level_for(metadata.target()) >= *metadata.level()
    }
}

pub fn workspace_only(rust_log: Option<&str>) -> impl Layer<Registry> + Clone {
    let config = LogConfig::parse(rust_log);
    filter_fn(move |metadata: &Metadata<'_>| config.allows(metadata))
}
