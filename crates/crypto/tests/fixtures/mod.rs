#![allow(dead_code)]

use std::fs;

pub fn value(fixture: &str, key: &str) -> String {
    let path = format!("{}/tests/fixtures/{fixture}", env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(path).expect("fixture file");
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(" = "))
        .unwrap_or_else(|| panic!("missing fixture key {key} in {fixture}"))
        .to_string()
}

pub fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).expect("hex pair"), 16).expect("hex")
        })
        .collect()
}

pub fn hex32(text: &str) -> [u8; 32] {
    hex(text).try_into().expect("32 bytes")
}

pub fn hex16(text: &str) -> [u8; 16] {
    hex(text).try_into().expect("16 bytes")
}
