//! How a CabPilot PC announces itself on the local network (DNS-SD over mDNS).
//!
//! The service type is [`crate::DNS_SD_SERVICE`]. Each instance carries two TXT
//! records and nothing else:
//!
//! | key | value |
//! |---|---|
//! | `v` | `1`, the discovery record version |
//! | `id` | the server id (32 lowercase hex characters, the same id the pairing link carries) |
//!
//! **Discovery is a hint, never trust.** Anyone on the network can announce any
//! id. A client uses an announcement only to learn *where* a server it is
//! already paired with currently is, and then connects with the key pin it
//! stored at pairing time. An impostor therefore fails the TLS handshake before
//! the client sends a token. Discovery never carries a pairing secret or a key.

use crate::pairing_uri::SERVER_ID_LEN;

pub const TXT_VERSION_KEY: &str = "v";
pub const TXT_VERSION: &str = "1";
pub const TXT_SERVER_ID_KEY: &str = "id";

/// The server id of one announcement, given its TXT records, or `None` if it is
/// not a valid CabPilot announcement (no `v=1`, or no well-formed `id`). Unknown
/// extra keys are ignored. The first record of a key wins, as RFC 6763 asks.
pub fn server_id_from_txt<'a>(
    records: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<&'a str> {
    let (mut version, mut id) = (None, None);
    for (key, value) in records {
        match key {
            TXT_VERSION_KEY if version.is_none() => version = Some(value),
            TXT_SERVER_ID_KEY if id.is_none() => id = Some(value),
            _ => {}
        }
    }
    (version == Some(TXT_VERSION))
        .then_some(id)
        .flatten()
        .filter(|id| is_server_id(id))
}

/// Longest DNS label (and so instance name) in bytes.
const MAX_LABEL_BYTES: usize = 63;

/// True for a well-formed server id: 32 lowercase hexadecimal characters.
pub fn is_server_id(text: &str) -> bool {
    text.len() == SERVER_ID_LEN
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A display name made safe for a DNS-SD instance name: control characters and
/// dots removed (a dot would split the label), surrounding space trimmed, at
/// most 63 bytes on a character boundary. Never empty.
pub fn instance_name(display_name: &str) -> String {
    let mut name = String::new();
    for ch in display_name.chars() {
        if ch.is_control() || ch == '.' {
            continue;
        }
        if name.len() + ch.len_utf8() > MAX_LABEL_BYTES {
            break;
        }
        name.push(ch);
    }
    let name = name.trim();
    if name.is_empty() {
        "CabPilot".to_owned()
    } else {
        name.to_owned()
    }
}

/// The `.local.` host name announced for a server, derived from its id so two
/// installations never collide: `cabpilot-1f0e96e0.local.`.
pub fn host_name(server_id: &str) -> String {
    let short: String = server_id
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(8)
        .collect();
    format!("cabpilot-{short}.local.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_ids_are_strict() {
        assert!(is_server_id("0123456789abcdef0123456789abcdef"));
        assert!(!is_server_id("0123456789ABCDEF0123456789abcdef"));
        assert!(!is_server_id("0123"));
        assert!(!is_server_id(&"g".repeat(32)));
        assert!(!is_server_id(""));
    }

    #[test]
    fn the_shared_fixture_decides_which_announcements_count() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/protocol/fixtures/discovery-records.json"
        ))
        .unwrap();
        let pairs = |case: &serde_json::Value| -> Vec<(String, String)> {
            case["txt"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
                .collect()
        };
        for case in fixture["valid"].as_array().unwrap() {
            let records = pairs(case);
            let got = server_id_from_txt(records.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            assert_eq!(got, case["serverId"].as_str(), "{}", case["name"]);
        }
        for case in fixture["invalid"].as_array().unwrap() {
            let records = pairs(case);
            let got = server_id_from_txt(records.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            assert_eq!(got, None, "{}", case["name"]);
        }
    }

    #[test]
    fn the_first_record_of_a_key_wins() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            server_id_from_txt([
                ("v", "1"),
                ("id", id),
                ("id", "ffffffffffffffffffffffffffffffff")
            ]),
            Some(id)
        );
        assert_eq!(
            server_id_from_txt([("v", "2"), ("v", "1"), ("id", id)]),
            None
        );
    }

    #[test]
    fn instance_names_are_safe_labels() {
        assert_eq!(
            instance_name("CabPilot on DESKTOP-1"),
            "CabPilot on DESKTOP-1"
        );
        // Dots and control characters are dropped, surrounding space is trimmed.
        assert_eq!(instance_name("  a.b\nc  "), "abc");
        assert_eq!(instance_name(""), "CabPilot");
        assert_eq!(instance_name("...\t"), "CabPilot");
        let long = "é".repeat(100);
        let name = instance_name(&long);
        assert!(name.len() <= 63 && name.chars().all(|c| c == 'é'));
    }

    #[test]
    fn host_names_are_derived_from_the_id() {
        assert_eq!(
            host_name("1f0e96e0e9e5bd995a0af0b883c04dcf"),
            "cabpilot-1f0e96e0.local."
        );
    }
}
