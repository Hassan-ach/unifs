//! specs/unifs-provider-api.md §11 micro-feature 9: pages, ranges, chunks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use unifs_provider_api::{
    download_plan, validate_chunk_size, validate_list_page, validate_page_request, ByteRange,
    Capabilities, DownloadPlan, Error, ObjectInfo, ProviderChecksumAlg, ProviderTimestamp,
};

fn info(id: &str, name: &str) -> ObjectInfo {
    let timestamp = ProviderTimestamp::from_provider_string("2026-01-01T00:00:00Z".to_owned());
    ObjectInfo {
        provider_object_id: id.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        size: 1,
        created_at: timestamp.clone(),
        modified_at: timestamp,
        checksum: None,
    }
}

fn capabilities(range_reads: bool) -> Capabilities {
    Capabilities { piece_alignment: 1, checksum_algorithm: ProviderChecksumAlg::Md5, range_reads }
}

#[test]
fn page_request_bounds_and_empty_token() {
    assert_eq!(validate_page_request(0, None).unwrap_err(), Error::list_page_size(0));
    assert_eq!(validate_page_request(1001, None).unwrap_err(), Error::list_page_size(1001));

    for size in [1, 1000] {
        let request = validate_page_request(size, None).unwrap();
        assert_eq!(request.page_size, size);
        assert_eq!(request.page_token, None);
    }

    let token = "x".repeat(1024);
    let request = validate_page_request(1, Some(&token)).unwrap();
    assert_eq!(request.page_token.map(|token| token.as_str().to_owned()), Some(token));

    let too_long = "x".repeat(1025);
    let error = validate_page_request(1, Some(&too_long)).unwrap_err();
    assert_eq!(error, Error::list_page_token_too_long(1025, 1024));
    assert_eq!(error.detail(), "length");

    let empty = validate_page_request(1, Some("")).unwrap();
    assert_eq!(empty.page_token, None);
}

#[test]
fn list_page_checks_items_count_ids_and_next_token() {
    let request = validate_page_request(1, None).unwrap();
    let first = info("id-a", "a.bin");
    let second = info("id-b", "b.bin");

    let page = validate_list_page(&request, std::slice::from_ref(&first), None).unwrap();
    assert_eq!(page.items, vec![first.clone()]);
    assert_eq!(page.next_token, None);

    let too_large =
        validate_list_page(&request, &[first.clone(), second.clone()], None).unwrap_err();
    assert_eq!(too_large, Error::list_page_too_large());

    let duplicate = info("id-a", "c.bin");
    let two_item_request = validate_page_request(2, None).unwrap();
    let duplicate_error =
        validate_list_page(&two_item_request, &[first.clone(), duplicate], None).unwrap_err();
    assert_eq!(duplicate_error, Error::list_duplicate_id());

    let token = "x".repeat(1025);
    let token_error =
        validate_list_page(&request, std::slice::from_ref(&first), Some(&token)).unwrap_err();
    assert_eq!(token_error, Error::list_page_token_too_long(1025, 1024));

    let empty_next = validate_list_page(&request, std::slice::from_ref(&first), Some("")).unwrap();
    assert_eq!(empty_next.next_token, None);

    let mut invalid = first.clone();
    invalid.provider_object_id = vec![b'x'; 257];
    assert_eq!(
        validate_list_page(&request, &[invalid], None).unwrap_err(),
        Error::object_id_invalid()
    );
}

#[test]
fn download_plan_applies_the_ordered_section_6_3_rules() {
    let object_size = 100;

    let unsupported =
        download_plan(&capabilities(false), object_size, Some(ByteRange { start: 10, max_len: 5 }))
            .unwrap_err();
    assert_eq!(unsupported, Error::download_range_unsupported());

    let empty_range =
        download_plan(&capabilities(true), object_size, Some(ByteRange { start: 10, max_len: 0 }))
            .unwrap_err();
    assert_eq!(empty_range, Error::download_range_empty(10));
    assert_eq!(empty_range.context().start_offset(), Some(10));

    assert_eq!(
        download_plan(&capabilities(true), object_size, None).unwrap(),
        DownloadPlan::Window { start: 0, max_len: 100 }
    );
    assert_eq!(
        download_plan(&capabilities(true), object_size, Some(ByteRange { start: 100, max_len: 5 }))
            .unwrap(),
        DownloadPlan::Empty
    );
    assert_eq!(
        download_plan(&capabilities(true), object_size, Some(ByteRange { start: 101, max_len: 5 }))
            .unwrap(),
        DownloadPlan::Empty
    );
    assert_eq!(
        download_plan(&capabilities(true), object_size, Some(ByteRange { start: 10, max_len: 7 }))
            .unwrap(),
        DownloadPlan::Window { start: 10, max_len: 7 }
    );
}

#[test]
fn read_chunk_maximum_bounds_are_checked() {
    assert_eq!(validate_chunk_size(0).unwrap_err(), Error::download_chunk_size(0));
    assert_eq!(
        validate_chunk_size(16_777_217).unwrap_err(),
        Error::download_chunk_size(16_777_217)
    );
    assert_eq!(validate_chunk_size(1), Ok(()));
    assert_eq!(validate_chunk_size(16_777_216), Ok(()));

    let error = validate_chunk_size(0).unwrap_err();
    assert_eq!(error.detail(), "chunk_size");
    assert_eq!(error.context().chunk_size(), Some(0));
}
