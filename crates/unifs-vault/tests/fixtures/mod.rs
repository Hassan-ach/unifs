#![allow(dead_code)]

use std::fs;

pub struct NameRow {
    pub category: String,
    pub kind: String,
    pub text: String,
    pub revision: String,
    pub suffix: String,
}

pub fn name_rows() -> Vec<NameRow> {
    let path = format!("{}/tests/fixtures/names.txt", env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(path).expect("names fixture");
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            NameRow {
                category: fields.first().copied().unwrap_or_default().to_owned(),
                kind: fields.get(1).copied().unwrap_or_default().to_owned(),
                text: fields.get(2).copied().unwrap_or_default().to_owned(),
                revision: fields.get(3).copied().unwrap_or_default().to_owned(),
                suffix: fields.get(4).copied().unwrap_or_default().to_owned(),
            }
        })
        .collect()
}
