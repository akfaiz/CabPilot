//! Helpers for the game's `.sii` text format: `unit_type : name { key: value }`
//! with `#` and `//` comments. Only the small part the map needs is read, and
//! text that does not fit is skipped, never an error: these files are edited by
//! hand and mods are not always tidy.

/// The line without a trailing `#` or `//` comment (outside quotes).
pub(crate) fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b'#' if !in_quotes => return &line[..i],
            b'/' if !in_quotes && bytes.get(i + 1) == Some(&b'/') => return &line[..i],
            _ => {}
        }
    }
    line
}

/// The text between the first pair of double quotes after a colon.
pub(crate) fn quoted(rest: &str) -> Option<&str> {
    let rest = rest.trim_start().strip_prefix(':')?;
    let start = rest.find('"')? + 1;
    let end = rest[start..].find('"')? + start;
    Some(&rest[start..end])
}

/// `key: value` split at the first colon, both sides trimmed. `None` if there
/// is no colon or the key is empty.
pub(crate) fn key_value(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty()).then_some((key, value.trim()))
}

/// The unit header `kind : kind.name` of a line, returning the part after the
/// first dot of the unit's name: `road_look : road.look0 {` gives `look0`.
/// The opening brace may follow on the same line.
pub(crate) fn unit_name<'a>(line: &'a str, kind: &str) -> Option<&'a str> {
    // The kind must be a whole word: `road_look_template` is another unit type.
    let rest = line.strip_prefix(kind)?.trim_start();
    let name = rest.strip_prefix(':')?;
    let name = name.trim().trim_end_matches('{').trim();
    let (_, after) = name.split_once('.')?;
    (!after.is_empty()).then_some(after)
}
