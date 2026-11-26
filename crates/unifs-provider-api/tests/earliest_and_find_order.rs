//! specs/unifs-provider-api.md §11 micro-feature 8: earliest and find order.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use unifs_provider_api::{
    earliest_objects, validate_find_result, Error, ObjectInfo, ProviderTimestamp,
};

const FIXTURE: &str = include_str!("fixtures/find_order.txt");

fn info(created: &str, id: &str, name: &str) -> ObjectInfo {
    let timestamp = if created.starts_with("unparsed-") {
        ProviderTimestamp { original_string: created.to_owned(), parsed_unix_ms: None }
    } else {
        ProviderTimestamp::from_provider_string(created.to_owned())
    };
    ObjectInfo {
        provider_object_id: id.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        size: 1,
        created_at: timestamp.clone(),
        modified_at: timestamp,
        checksum: None,
    }
}

fn ids(items: &[ObjectInfo]) -> Vec<String> {
    items.iter().map(|item| String::from_utf8(item.provider_object_id.clone()).unwrap()).collect()
}

#[test]
fn earliest_objects_keeps_all_earliest_ties_in_key_order() {
    // specs/unifs-provider-api.md §6.4 and fixtures/find_order.txt.
    let items: Vec<ObjectInfo> = FIXTURE
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let parts: Vec<&str> = line.split('|').collect();
            info(parts[0], parts[1], parts[2])
        })
        .collect();
    let mut expected: Vec<(u64, String)> = FIXTURE
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('|').collect();
            parts[3].parse::<u64>().ok().map(|rank| (rank, parts[1].to_owned()))
        })
        .collect();
    expected.sort_by_key(|(rank, _)| *rank);
    let expected_ids: Vec<String> = expected.into_iter().map(|(_, id)| id).collect();

    assert_eq!(ids(&earliest_objects(&items)), expected_ids);
}

#[test]
fn earliest_id_ties_follow_raw_bytes() {
    // specs/unifs-provider-api.md §6.4: the id key is the raw bytes, with no text decoding.
    let mut high = info("2026-01-01T00:00:00Z", "placeholder", "same.bin");
    let mut low = high.clone();
    high.provider_object_id = vec![0xff];
    low.provider_object_id = vec![0x01];
    let ordered = earliest_objects(&[high, low]);
    assert_eq!(ordered[0].provider_object_id, &[0x01]);
    assert_eq!(ordered[1].provider_object_id, &[0xff]);
}

#[test]
fn earliest_objects_handles_empty_single_and_unparsed_times() {
    assert!(earliest_objects(&[]).is_empty());

    let single = vec![info("unparsed-z", "id-z", "z.bin")];
    assert_eq!(ids(&earliest_objects(&single)), vec!["id-z"]);

    let unparsed = vec![info("unparsed-a", "id-a", "a.bin"), info("unparsed-b", "id-b", "b.bin")];
    assert_eq!(ids(&earliest_objects(&unparsed)), vec!["id-a"]);
}

#[test]
fn find_result_rejects_unsorted_and_duplicate_ids() {
    let sorted = vec![
        info("2026-01-01T00:00:00Z", "id-a", "same.bin"),
        info("2026-01-01T00:00:00Z", "id-b", "same.bin"),
    ];
    assert_eq!(validate_find_result(&sorted).unwrap(), sorted);

    let unsorted = vec![
        info("2026-01-02T00:00:00Z", "id-a", "b.bin"),
        info("2026-01-01T00:00:00Z", "id-b", "a.bin"),
    ];
    assert_eq!(validate_find_result(&unsorted).unwrap_err(), Error::find_unsorted());

    let duplicate = vec![
        info("2026-01-01T00:00:00Z", "id-a", "a.bin"),
        info("2026-01-02T00:00:00Z", "id-a", "b.bin"),
    ];
    assert_eq!(validate_find_result(&duplicate).unwrap_err(), Error::find_duplicate_id());
}

#[test]
fn find_result_validates_each_item_before_ordering() {
    let mut invalid = info("2026-01-01T00:00:00Z", "id-a", "a.bin");
    invalid.provider_object_id = vec![b'a'; 257];
    assert_eq!(validate_find_result(&[invalid]).unwrap_err(), Error::object_id_invalid());
}
