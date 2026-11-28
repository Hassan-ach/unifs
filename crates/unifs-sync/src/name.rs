use crate::error::Error;

const NAME_MAX_SCALARS: usize = 255;

pub fn suffixed_name(name: &str, ordinal: u32) -> Result<String, Error> {
    if ordinal < 2 {
        return Err(Error::suffix_exhausted());
    }
    let (stem, extension) = split_extension(name);
    let candidate = format!("{stem} ({ordinal}){extension}");
    if candidate.chars().count() > NAME_MAX_SCALARS {
        return Err(Error::name_too_long());
    }
    Ok(candidate)
}

pub fn next_free_name(name: &str, taken: impl Fn(&str) -> bool) -> Result<String, Error> {
    let mut ordinal = 2u32;
    loop {
        let candidate = suffixed_name(name, ordinal)?;
        if !taken(&candidate) {
            return Ok(candidate);
        }
        ordinal = ordinal.checked_add(1).ok_or_else(Error::suffix_exhausted)?;
    }
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => name.split_at(dot),
        _ => (name, ""),
    }
}
