#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::*;

struct SequenceRng(u8);

impl Rng for SequenceRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        for byte in dest {
            *byte = self.0;
            self.0 = self.0.wrapping_add(1);
        }
        Ok(())
    }
}

fn root(label: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let id = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::env::temp_dir().join(format!("unifs-local-objects-{}-{label}-{id}", std::process::id()))
}

fn object() -> ProviderObjectId {
    ProviderObjectId::new("m1".to_owned()).expect("object id")
}

#[test]
fn a_stored_object_round_trips_and_is_not_plaintext_on_disk() {
    let path = root("round-trip");
    let _ = std::fs::remove_dir_all(&path);
    let store = ObjectStore::open(&path, Box::new(SequenceRng(11))).expect("store");
    let plaintext = b"secret local file contents";

    store.write(&object(), plaintext).expect("write");
    let stored = std::fs::read(store.path(&object())).expect("blob");
    assert!(stored.windows(plaintext.len()).all(|window| window != plaintext));
    assert!(stored.starts_with(crypto::CONTAINER_MAGIC));
    assert_eq!(store.read(&object()).expect("read"), plaintext);

    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn a_reopened_store_uses_the_same_key() {
    let path = root("reuse-key");
    let _ = std::fs::remove_dir_all(&path);
    let first = ObjectStore::open(&path, Box::new(SequenceRng(3))).expect("store");
    first.write(&object(), b"payload").expect("write");
    let key = *first.key.expose();

    let reopened = ObjectStore::open(&path, Box::new(SequenceRng(99))).expect("store");
    assert_eq!(*reopened.key.expose(), key);
    assert_eq!(reopened.read(&object()).expect("read"), b"payload");

    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn a_range_read_decrypts_only_the_covering_segments() {
    let path = root("range-read");
    let _ = std::fs::remove_dir_all(&path);
    let store = ObjectStore::open(&path, Box::new(SequenceRng(23))).expect("store");
    let plaintext: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    let id = ProviderObjectId::new("range".to_owned()).expect("id");
    store.write(&id, &plaintext).expect("write");

    for (start, length) in [(0u64, 10u64), (65_000, 2_000), (70_000, 5_000), (149_990, 10)] {
        let expected = plaintext[start as usize..(start + length) as usize].to_vec();
        assert_eq!(
            store.read_range(&id, plaintext.len() as u64, start, length).expect("range"),
            expected
        );
    }
    assert!(store
        .read_range(&id, plaintext.len() as u64, 150_000, 0)
        .expect("empty tail")
        .is_empty());
    assert_eq!(store.read(&id).expect("whole"), plaintext);

    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn removing_an_object_deletes_its_blob() {
    let path = root("remove");
    let _ = std::fs::remove_dir_all(&path);
    let store = ObjectStore::open(&path, Box::new(SequenceRng(5))).expect("store");
    store.write(&object(), b"payload").expect("write");
    let blob = store.path(&object());

    store.remove(&object()).expect("remove");
    assert!(!blob.exists());
    store.remove(&object()).expect("idempotent remove");

    let _ = std::fs::remove_dir_all(path);
}
