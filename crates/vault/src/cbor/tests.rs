use super::*;

#[test]
fn canonicalize_sorts_tagged_maps_and_non_text_keys() {
    let mut value = Value::Map(vec![
        (Value::Text("b".into()), Value::Integer(1.into())),
        (
            Value::Text("a".into()),
            Value::Tag(
                1,
                Box::new(Value::Map(vec![
                    (Value::Text("d".into()), Value::Integer(4.into())),
                    (Value::Text("c".into()), Value::Integer(3.into())),
                ])),
            ),
        ),
    ]);
    canonicalize(&mut value).unwrap();
    let entries = value.as_map().unwrap();
    assert_eq!(entries.first().unwrap().0.as_text(), Some("a"));
    let inner = entries.first().unwrap().1.as_tag().unwrap().1;
    let inner_entries = inner.as_map().unwrap();
    assert_eq!(inner_entries.first().unwrap().0.as_text(), Some("c"));
    assert_eq!(inner_entries.get(1).unwrap().0.as_text(), Some("d"));
    assert!(!key_sort_key(&Value::Bytes(vec![1])).unwrap().is_empty());
}

#[test]
fn a_well_formed_indefinite_text_item_is_scanned_to_its_break() {
    let consumed = scan(&[0x7f, 0x61, b'a', 0xff]).unwrap();
    assert_eq!(consumed, 4);
}

#[test]
fn indefinite_string_chunk_budget_and_nesting_are_rejected() {
    let mut budget = 0;
    let error = scan_indefinite_string(&[0x61, b'a', 0xff], 0, 3, &mut budget).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.cbor_limit");

    let mut budget = 10;
    let error = scan_indefinite_string(&[0x7f, 0xff], 0, 3, &mut budget).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.cbor_structure");
}
