#[must_use]
pub fn q_escape_literal(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 2);
    escaped.push('\'');
    for character in text.chars() {
        if matches!(character, '\\' | '\'') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped.push('\'');
    escaped
}

#[must_use]
pub fn q_escape_parent(parent: &str) -> String {
    percent_encode(&format!("{} in parents and trashed = false", q_escape_literal(parent)))
}

#[must_use]
pub fn q_escape_name_eq(name: &str, parent: &str) -> String {
    let q = format!(
        "name = {} and {} in parents and trashed = false",
        q_escape_literal(name),
        q_escape_literal(parent)
    );
    percent_encode(&q)
}

fn percent_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'*' | b'-' | b'.' | b'_') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(hex_digit(byte >> 4));
            encoded.push(hex_digit(byte & 0x0f));
        }
    }
    encoded
}

fn hex_digit(value: u8) -> char {
    char::from(if value < 10 { b'0' + value } else { b'A' + value - 10 })
}
