//! The OSC 7501 status that an Agent program reports beside its screen.

/// The latest status, with what follows the byte that ends it. A capability
/// query (`\x1b]7501;?`) is none and is passed over. An error means that the
/// latest status is not complete, so none can be trusted.
pub(in crate::terminal_host::server) fn latest_status(
    raw: &str,
) -> Option<Result<(&str, &str), ()>> {
    raw.rmatch_indices("\x1b]7501;").find_map(|(pos, marker)| {
        let data = &raw[pos + marker.len()..];
        match data.split_once(['\x07', '\x1b']) {
            Some(("?", _)) => None,
            Some(pair) => Some(Ok(pair)),
            None => Some(Err(())),
        }
    })
}
