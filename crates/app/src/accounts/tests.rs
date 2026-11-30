use super::same_display_identifier;

#[test]
fn display_identifiers_compare_by_nfc_and_unicode_case() {
    assert!(same_display_identifier("Cafe\u{301}@Example.com", "Café@example.com"));
    assert!(same_display_identifier("Ä@example.com", "ä@example.com"));
    assert!(!same_display_identifier("a@example.com", "b@example.com"));
}
