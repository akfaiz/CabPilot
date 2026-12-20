//! The game's 64-bit names ("tokens"): up to 12 characters from
//! `0-9`, `a-z` and `_`, packed in base 38 with the first character in the
//! lowest digit. Map items refer to prefabs, road looks and cities by token.

const BASE: u64 = 38;
/// Most characters a token can hold.
pub const MAX_LEN: usize = 12;

fn digit(c: char) -> Option<u64> {
    match c {
        '0'..='9' => Some(u64::from(c) - u64::from('0') + 1),
        'a'..='z' => Some(u64::from(c) - u64::from('a') + 11),
        '_' => Some(37),
        _ => None,
    }
}

/// The token for `name`, or `None` if it is longer than 12 characters or
/// holds a character other than `0-9`, `a-z`, `_` (upper case is accepted and
/// lowered, as the game does).
pub fn string_to_token(name: &str) -> Option<u64> {
    if name.chars().count() > MAX_LEN {
        return None;
    }
    let mut token = 0_u64;
    let mut scale = 1_u64;
    for c in name.chars() {
        token += digit(c.to_ascii_lowercase())? * scale;
        scale *= BASE; // 38^12 < 2^64, so twelve characters never overflow
    }
    Some(token)
}

/// The name a token stands for.
pub fn token_to_string(mut token: u64) -> String {
    let mut out = String::new();
    while token != 0 {
        let d = (token % BASE) as u8;
        token /= BASE;
        out.push(match d {
            0 => '?', // a zero digit inside a token cannot be spelled
            1..=10 => char::from(b'0' + d - 1),
            11..=36 => char::from(b'a' + d - 11),
            _ => '_',
        });
    }
    out
}
