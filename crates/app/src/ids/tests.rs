use super::*;
use testkit::build_fixed_rng;

#[test]
fn generated_identifiers_are_version_four_uuids() {
    let mut rng = build_fixed_rng(11);
    let id = new_uuid(&mut rng).unwrap();
    assert_eq!(id.get_version_num(), 4);
    assert_eq!(id.get_variant(), uuid::Variant::RFC4122);
}

#[test]
fn derived_request_ids_are_unique_per_revision_and_index() {
    let first = derived_request(3, 0);
    let second = derived_request(3, 1);
    let third = derived_request(4, 0);
    assert_ne!(first, second);
    assert_ne!(second, third);
    assert_ne!(first, third);
}
