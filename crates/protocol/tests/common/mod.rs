#![allow(dead_code)]

use serde::{de::DeserializeOwned, Serialize};

pub fn round_trip<T>(value: &T)
where
    T: Serialize + DeserializeOwned,
{
    let mut first = Vec::new();
    ciborium::into_writer(value, &mut first).expect("serialize");
    let decoded: T = ciborium::from_reader(first.as_slice()).expect("deserialize");
    let mut second = Vec::new();
    ciborium::into_writer(&decoded, &mut second).expect("reserialize");
    assert_eq!(first, second);
}

pub fn decoded<T>(value: &T) -> T
where
    T: Serialize + DeserializeOwned,
{
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes).expect("serialize");
    ciborium::from_reader(bytes.as_slice()).expect("deserialize")
}
