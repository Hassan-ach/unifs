use std::collections::HashMap;

use crate::error::Error;

use super::fields::{FieldKind, FieldSpec};
use super::ConfigValue;

pub(super) fn resolve_field(
    spec: &FieldSpec,
    supplied: &HashMap<String, ConfigValue>,
) -> Result<FieldResolved, Error> {
    match supplied.get(spec.key_path) {
        None => Ok(FieldResolved::from_defaults(spec)),
        Some(value) => match (spec.kind, value) {
            (FieldKind::U32, ConfigValue::U32(v)) => validate_u32(spec, *v),
            (FieldKind::U64, ConfigValue::U64(v)) => validate_u64(spec, *v),
            (FieldKind::I32, ConfigValue::I32(v)) => validate_i32(spec, *v),
            _ => Err(Error::invalid_type(spec.key_path)),
        },
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum FieldResolved {
    U32(u32),
    U64(u64),
    I32(i32),
}

impl FieldResolved {
    pub(super) fn from_defaults(spec: &FieldSpec) -> Self {
        match spec.kind {
            FieldKind::U32 => Self::U32(spec.default_u32),
            FieldKind::U64 => Self::U64(spec.default_u64),
            FieldKind::I32 => Self::I32(spec.default_i32),
        }
    }
}

fn validate_u32(spec: &FieldSpec, value: u32) -> Result<FieldResolved, Error> {
    if (spec.min_u32..=spec.max_u32).contains(&value) {
        Ok(FieldResolved::U32(value))
    } else {
        Err(Error::out_of_range(spec.key_path, u64::from(spec.min_u32), u64::from(spec.max_u32)))
    }
}

fn validate_u64(spec: &FieldSpec, value: u64) -> Result<FieldResolved, Error> {
    if (spec.min_u64..=spec.max_u64).contains(&value) {
        Ok(FieldResolved::U64(value))
    } else {
        Err(Error::out_of_range(spec.key_path, spec.min_u64, spec.max_u64))
    }
}

fn validate_i32(spec: &FieldSpec, value: i32) -> Result<FieldResolved, Error> {
    if (spec.min_i32..=spec.max_i32).contains(&value) {
        Ok(FieldResolved::I32(value))
    } else {
        Err(Error::out_of_range(
            spec.key_path,
            i64::from(spec.min_i32) as u64,
            i64::from(spec.max_i32) as u64,
        ))
    }
}
