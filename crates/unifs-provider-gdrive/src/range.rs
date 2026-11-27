use unifs_provider_api::Error;

#[must_use = "a malformed Range header means the session state is unknown"]
pub fn parse_308_range(range: Option<&str>, total_size: u64) -> Result<u64, Error> {
    let _ = total_size;
    let Some(text) = range else {
        return Ok(0);
    };
    let Some(last) = text.strip_prefix("bytes=0-") else {
        return Err(Error::upload_session_missing());
    };
    if last.is_empty() || !last.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::upload_session_missing());
    }
    let last = last.parse::<u64>().map_err(|_| Error::upload_session_missing())?;
    last.checked_add(1).ok_or_else(Error::upload_session_missing)
}
