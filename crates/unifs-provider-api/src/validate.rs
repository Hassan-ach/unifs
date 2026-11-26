//! Pure validation shared by provider implementations (specs/unifs-provider-api.md §4.1).

use std::collections::HashSet;

use unifs_types::{ProviderChecksumAlg, ProviderObjectId, ProviderTimestamp};

use crate::error::Error;
use crate::secrets::{Credentials, UploadToken};
use crate::values::{
    BrowserUrl, Capabilities, DisplayIdentifier, ListPage, MimeType, ObjectInfo, ObjectName,
    PageRequest, BROWSER_URL_MAX_LEN, DISPLAY_IDENTIFIER_MAX_CHARS, MIME_TYPE_MAX_LEN,
    OBJECT_NAME_MAX_LEN, PAGE_SIZE_MAX, PAGE_TOKEN_MAX_LEN,
};

/// Accepts 1 to 4096 opaque credential bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_credentials(bytes: &[u8]) -> Result<Credentials, Error> {
    Credentials::from_bytes(bytes)
}

/// Accepts 1 to 8192 opaque upload-token bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_upload_token(bytes: &[u8]) -> Result<UploadToken, Error> {
    UploadToken::from_bytes(bytes)
}

/// Accepts 1 to 255 bytes of ASCII letters, digits, `.`, `_`, or `-` (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_object_name(bytes: &[u8]) -> Result<ObjectName, Error> {
    let valid_char =
        |byte: &u8| byte.is_ascii_alphanumeric() || matches!(*byte, b'.' | b'_' | b'-');
    if bytes.is_empty() || bytes.len() > OBJECT_NAME_MAX_LEN || !bytes.iter().all(valid_char) {
        return Err(Error::object_name_invalid());
    }
    Ok(ObjectName::new(bytes.to_vec()))
}

/// Accepts one printable `type/subtype` of at most 255 bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_mime_type(bytes: &[u8]) -> Result<MimeType, Error> {
    let printable = bytes.iter().all(|byte| (33..=126).contains(byte));
    let separator = bytes.iter().position(|byte| *byte == b'/');
    let valid = !bytes.is_empty()
        && bytes.len() <= MIME_TYPE_MAX_LEN
        && printable
        && separator.is_some_and(|index| index > 0 && index + 1 < bytes.len())
        && bytes.iter().filter(|byte| **byte == b'/').count() == 1;
    if !valid {
        return Err(Error::mime_type_invalid());
    }
    Ok(MimeType::new(bytes.to_vec()))
}

/// Accepts HTTPS URLs and loopback HTTP URLs of at most 4096 bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_browser_url(bytes: &[u8]) -> Result<BrowserUrl, Error> {
    let https = bytes.starts_with(b"https://");
    if bytes.is_empty() || bytes.len() > BROWSER_URL_MAX_LEN || !(https || loopback_http(bytes)) {
        return Err(Error::authorize_url_invalid());
    }
    Ok(BrowserUrl::new(bytes.to_vec()))
}

/// The host is exactly `127.0.0.1` or `localhost`, then a delimiter or the end.
fn loopback_http(bytes: &[u8]) -> bool {
    const HOSTS: [&[u8]; 2] = [b"http://127.0.0.1", b"http://localhost"];
    HOSTS.iter().any(|host| {
        let Some(rest) = bytes.strip_prefix(*host) else {
            return false;
        };
        rest.first().is_none_or(|byte| matches!(*byte, b'/' | b':' | b'?' | b'#'))
    })
}

/// Accepts non-empty display text of at most 320 characters (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_display_identifier(text: &str) -> Result<DisplayIdentifier, Error> {
    let count = text.chars().count();
    if count == 0 || count > DISPLAY_IDENTIFIER_MAX_CHARS {
        return Err(Error::display_identifier_invalid());
    }
    Ok(DisplayIdentifier::new(text.to_owned()))
}

/// Accepts a positive alignment and the v1 `md5` checksum algorithm (spec §5.3).
#[must_use = "parse errors must be handled"]
pub fn validate_capabilities(
    piece_alignment: u64,
    checksum_algorithm: ProviderChecksumAlg,
    range_reads: bool,
) -> Result<Capabilities, Error> {
    if piece_alignment == 0 {
        return Err(Error::capabilities_alignment());
    }
    Ok(Capabilities { piece_alignment, checksum_algorithm, range_reads })
}

/// Checks untrusted object metadata in the field order of spec §5.4.
#[must_use = "parse errors must be handled"]
pub fn validate_object_info(info: &ObjectInfo) -> Result<ObjectInfo, Error> {
    if ProviderObjectId::parse_bytes(&info.provider_object_id).is_err() {
        return Err(Error::object_id_invalid());
    }
    validate_object_name(&info.name)?;
    validate_timestamp(&info.created_at)?;
    validate_timestamp(&info.modified_at)?;
    if let Some(checksum) = &info.checksum {
        let valid =
            matches!(checksum.algorithm, ProviderChecksumAlg::Md5) && checksum.digest.len() == 16;
        if !valid {
            return Err(Error::checksum_invalid());
        }
    }
    Ok(info.clone())
}

/// Accepts page size 1 to 1000 and an optional text token of at most 1024 bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_page_request(
    page_size: u64,
    page_token: Option<&str>,
) -> Result<PageRequest, Error> {
    if page_size == 0 || page_size > PAGE_SIZE_MAX {
        return Err(Error::list_page_size(page_size));
    }
    let page_token = page_token.filter(|token| !token.is_empty());
    validate_optional_page_token(page_token)?;
    Ok(PageRequest { page_size, page_token: page_token.map(str::to_owned) })
}

/// Validates one list page against its request (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_list_page(
    request: &PageRequest,
    items: &[ObjectInfo],
    next_token: Option<&str>,
) -> Result<ListPage, Error> {
    for item in items {
        validate_object_info(item)?;
    }
    if items.len() as u64 > request.page_size {
        return Err(Error::list_page_too_large());
    }

    let mut seen = HashSet::new();
    for item in items {
        if !seen.insert(item.provider_object_id.as_slice()) {
            return Err(Error::list_duplicate_id());
        }
    }

    let next_token = next_token.filter(|token| !token.is_empty());
    validate_optional_page_token(next_token)?;
    Ok(ListPage { items: items.to_vec(), next_token: next_token.map(str::to_owned) })
}

fn validate_optional_page_token(token: Option<&str>) -> Result<(), Error> {
    if let Some(token) = token {
        if token.len() > PAGE_TOKEN_MAX_LEN {
            return Err(Error::list_page_token_too_long(
                token.len() as u64,
                PAGE_TOKEN_MAX_LEN as u64,
            ));
        }
    }
    Ok(())
}

fn validate_timestamp(timestamp: &ProviderTimestamp) -> Result<(), Error> {
    if timestamp.original_string.len() > ProviderTimestamp::MAX_ORIGINAL_LEN {
        return Err(Error::object_info_timestamp());
    }
    Ok(())
}
