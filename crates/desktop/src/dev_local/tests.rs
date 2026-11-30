use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn base(label: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let base =
        std::env::temp_dir().join(format!("unifs-dev-root-{label}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    base
}

#[test]
fn a_legacy_provider_directory_is_migrated_once() {
    let base = base("migrate");
    let legacy = base.join(LEGACY_ROOT);
    std::fs::create_dir_all(&legacy).expect("legacy root");
    std::fs::write(legacy.join("marker"), b"kept").expect("legacy marker");

    let root = provider_root(&base).expect("migration");
    assert_eq!(root, base.join(LOCAL_ROOT));
    assert!(root.join("marker").exists());
    assert!(!legacy.exists());

    let second = provider_root(&base).expect("second open");
    assert_eq!(second, root);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn a_new_provider_directory_is_left_alone() {
    let base = base("new");
    let root = base.join(LOCAL_ROOT);
    std::fs::create_dir_all(&root).expect("new root");

    assert_eq!(provider_root(&base).expect("open"), root);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn an_existing_new_directory_wins_over_a_legacy_one() {
    let base = base("both");
    let legacy = base.join(LEGACY_ROOT);
    std::fs::create_dir_all(&legacy).expect("legacy root");
    std::fs::write(legacy.join("legacy-marker"), b"old").expect("legacy marker");
    let root = base.join(LOCAL_ROOT);
    std::fs::create_dir_all(&root).expect("new root");
    std::fs::write(root.join("new-marker"), b"new").expect("new marker");

    assert_eq!(provider_root(&base).expect("open"), root);
    assert!(root.join("new-marker").exists());
    assert!(legacy.join("legacy-marker").exists());
    let _ = std::fs::remove_dir_all(base);
}
