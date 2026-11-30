use super::*;

fn entry(version: u32, byte: u8) -> KeyEntryWire {
    KeyEntryWire { version, key: vec![byte; 32] }
}

fn wire(vault: Vec<KeyEntryWire>, file: Vec<KeyEntryWire>) -> KeyListsWire {
    KeyListsWire { vault_keys: vault, file_keys: file }
}

fn bytes_of(value: &KeyListsWire) -> Vec<u8> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(value, &mut bytes).expect("encode");
    bytes
}

#[test]
fn accepts_one_vault_key_and_one_file_key() {
    let decoded =
        decode_lists(&bytes_of(&wire(vec![entry(1, 1)], vec![entry(1, 2)]))).expect("decode");
    assert_eq!(decoded.vault_keys().len(), 1);
    assert_eq!(decoded.file_keys().len(), 1);
}

#[test]
fn accepts_two_vault_keys_for_rotation() {
    let decoded = decode_lists(&bytes_of(&wire(vec![entry(1, 1), entry(2, 2)], vec![entry(1, 3)])))
        .expect("decode");
    assert_eq!(decoded.vault_keys().len(), 2);
}

#[test]
fn rejects_an_empty_vault_list() {
    assert_eq!(
        decode_lists(&bytes_of(&wire(vec![], vec![entry(1, 1)]))).unwrap_err(),
        Error::EnvelopeShape
    );
}

#[test]
fn rejects_three_vault_keys() {
    assert_eq!(
        decode_lists(&bytes_of(&wire(
            vec![entry(1, 1), entry(2, 2), entry(3, 3)],
            vec![entry(1, 4)]
        )))
        .unwrap_err(),
        Error::EnvelopeShape
    );
}

#[test]
fn rejects_zero_or_two_file_keys() {
    assert_eq!(
        decode_lists(&bytes_of(&wire(vec![entry(1, 1)], vec![]))).unwrap_err(),
        Error::EnvelopeShape
    );
    assert_eq!(
        decode_lists(&bytes_of(&wire(vec![entry(1, 1)], vec![entry(1, 2), entry(2, 3)])))
            .unwrap_err(),
        Error::EnvelopeShape
    );
}

#[test]
fn rejects_zero_and_duplicate_versions() {
    assert_eq!(
        decode_lists(&bytes_of(&wire(vec![entry(0, 1)], vec![entry(1, 2)]))).unwrap_err(),
        Error::EnvelopeShape
    );
    assert_eq!(
        decode_lists(&bytes_of(&wire(vec![entry(1, 1), entry(1, 2)], vec![entry(1, 3)])))
            .unwrap_err(),
        Error::EnvelopeShape
    );
}

#[test]
fn rejects_keys_that_are_not_32_bytes() {
    for length in [0usize, 31, 33] {
        let mut wrong = entry(1, 1);
        wrong.key = vec![0xAB; length];
        assert_eq!(
            decode_lists(&bytes_of(&wire(vec![wrong], vec![entry(1, 2)]))).unwrap_err(),
            Error::EnvelopeShape
        );
    }
}

#[test]
fn rejects_trailing_bytes_and_unknown_fields() {
    let mut bytes = bytes_of(&wire(vec![entry(1, 1)], vec![entry(1, 2)]));
    bytes.push(0);
    assert_eq!(decode_lists(&bytes).unwrap_err(), Error::EnvelopeShape);

    #[derive(Serialize)]
    struct Extra<'a> {
        vault_keys: &'a [KeyEntryWire],
        file_keys: &'a [KeyEntryWire],
        extra: u8,
    }
    let vault = vec![entry(1, 1)];
    let file = vec![entry(1, 2)];
    let mut unknown = Vec::new();
    ciborium::ser::into_writer(
        &Extra { vault_keys: &vault, file_keys: &file, extra: 1 },
        &mut unknown,
    )
    .expect("encode");
    assert_eq!(decode_lists(&unknown).unwrap_err(), Error::Cbor);
}

#[test]
fn rejects_non_cbor_and_oversized_bodies() {
    assert_eq!(decode_lists(&[0xff, 0x00]).unwrap_err(), Error::Cbor);
    assert_eq!(decode_lists(&vec![0u8; MAX_KEY_BODY_BYTES + 1]).unwrap_err(), Error::BodyTooLarge);
}
