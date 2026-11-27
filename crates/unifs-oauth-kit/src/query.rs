use percent_encoding::percent_decode_str;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MalformedComponent;

pub fn decode_form_component(input: &str) -> Result<String, MalformedComponent> {
    if !has_only_strict_escapes(input) {
        return Err(MalformedComponent);
    }

    let mut parts = Vec::new();
    for segment in input.split('+') {
        let decoded = percent_decode_str(segment).decode_utf8().map_err(|_| MalformedComponent)?;
        parts.push(decoded.into_owned());
    }
    Ok(parts.join(" "))
}

fn has_only_strict_escapes(input: &str) -> bool {
    let bytes = input.as_bytes();
    let mut byte_iter = bytes.iter().copied().peekable();
    while let Some(byte) = byte_iter.next() {
        if byte == b'%' {
            let high = byte_iter.next();
            let low = byte_iter.next();
            let strict = high.is_some_and(|b| b.is_ascii_hexdigit())
                && low.is_some_and(|b| b.is_ascii_hexdigit());
            if !strict {
                return false;
            }
        }
    }
    true
}
