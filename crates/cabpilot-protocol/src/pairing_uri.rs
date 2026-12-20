//! The pairing link carried in the QR code:
//!
//! ```text
//! cabpilot://pair?v=1&id=<serverId>&host=<address>&port=<port>&fp=<fingerprint>&s=<secret>
//! ```
//!
//! * `id`: the server id (32 lowercase hex characters).
//! * `host`: IPv4 address, `[IPv6]`, or a host name.
//! * `fp`: SHA-256 of the server's DER-encoded SubjectPublicKeyInfo, base64url
//!   without padding (43 characters). The app pins exactly this key for this
//!   server and for nothing else.
//! * `s`: the one-use pairing secret, base64url without padding. It expires
//!   after two minutes and is worthless once redeemed.
//!
//! The link contains no permanent credential. It is secret material for its
//! short lifetime: never log it or put it in a crash report.

/// Length of an unpadded base64url SHA-256 digest.
pub const FINGERPRINT_LEN: usize = 43;
pub const SERVER_ID_LEN: usize = 32;

#[derive(Clone, PartialEq, Eq)]
pub struct PairingUri {
    pub server_id: String,
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub secret: String,
}

impl core::fmt::Debug for PairingUri {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PairingUri")
            .field("server_id", &self.server_id)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("fingerprint", &self.fingerprint)
            .field("secret", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingUriError {
    NotAPairingLink,
    UnsupportedVersion,
    Missing(&'static str),
    Invalid(&'static str),
    Duplicate(&'static str),
}

impl core::fmt::Display for PairingUriError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotAPairingLink => write!(f, "not a CabPilot pairing link"),
            Self::UnsupportedVersion => write!(f, "unsupported pairing link version"),
            Self::Missing(field) => write!(f, "pairing link is missing '{field}'"),
            Self::Invalid(field) => write!(f, "pairing link has an invalid '{field}'"),
            Self::Duplicate(field) => write!(f, "pairing link repeats '{field}'"),
        }
    }
}

impl PairingUriError {
    /// Stable text form used by the shared fixtures: `NotAPairingLink`,
    /// `UnsupportedVersion`, `Missing:<field>`, `Invalid:<field>`, `Duplicate:<field>`.
    pub fn code(&self) -> String {
        match self {
            Self::NotAPairingLink => "NotAPairingLink".to_owned(),
            Self::UnsupportedVersion => "UnsupportedVersion".to_owned(),
            Self::Missing(field) => format!("Missing:{field}"),
            Self::Invalid(field) => format!("Invalid:{field}"),
            Self::Duplicate(field) => format!("Duplicate:{field}"),
        }
    }
}

impl std::error::Error for PairingUriError {}

fn is_base64url(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_lower_hex(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Characters allowed in `host` (IP literals and DNS names; no separators
/// that could smuggle another parameter).
fn is_host(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 253
        && text.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']' | b'%')
        })
}

/// Digits only, one to five of them, within 1..=65535. No sign, no spaces, so
/// every implementation of this link format accepts exactly the same ports.
fn parse_port(text: &str) -> Result<u16, PairingUriError> {
    if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(PairingUriError::Invalid("port"));
    }
    text.parse().map_err(|_| PairingUriError::Invalid("port"))
}

impl PairingUri {
    /// Check the fields without building the string.
    pub fn validate(&self) -> Result<(), PairingUriError> {
        if self.server_id.len() != SERVER_ID_LEN || !is_lower_hex(&self.server_id) {
            return Err(PairingUriError::Invalid("id"));
        }
        if !is_host(&self.host) {
            return Err(PairingUriError::Invalid("host"));
        }
        if self.port == 0 {
            return Err(PairingUriError::Invalid("port"));
        }
        if self.fingerprint.len() != FINGERPRINT_LEN || !is_base64url(&self.fingerprint) {
            return Err(PairingUriError::Invalid("fp"));
        }
        if !is_base64url(&self.secret) || self.secret.len() > 128 {
            return Err(PairingUriError::Invalid("s"));
        }
        Ok(())
    }

    pub fn to_uri(&self) -> Result<String, PairingUriError> {
        self.validate()?;
        Ok(format!(
            "cabpilot://pair?v=1&id={}&host={}&port={}&fp={}&s={}",
            self.server_id, self.host, self.port, self.fingerprint, self.secret
        ))
    }

    pub fn parse(text: &str) -> Result<Self, PairingUriError> {
        let query = text
            .strip_prefix("cabpilot://pair?")
            .ok_or(PairingUriError::NotAPairingLink)?;

        let (mut version, mut id, mut host, mut port, mut fp, mut secret) =
            (None, None, None, None, None, None);
        for pair in query.split('&') {
            let (key, value) = pair
                .split_once('=')
                .ok_or(PairingUriError::Invalid("query"))?;
            let (slot, name) = match key {
                "v" => (&mut version, "v"),
                "id" => (&mut id, "id"),
                "host" => (&mut host, "host"),
                "port" => (&mut port, "port"),
                "fp" => (&mut fp, "fp"),
                "s" => (&mut secret, "s"),
                // Unknown keys are ignored so later versions can add fields.
                _ => continue,
            };
            if slot.replace(value).is_some() {
                return Err(PairingUriError::Duplicate(name));
            }
        }

        if version.ok_or(PairingUriError::Missing("v"))? != "1" {
            return Err(PairingUriError::UnsupportedVersion);
        }
        let uri = Self {
            server_id: id.ok_or(PairingUriError::Missing("id"))?.to_owned(),
            host: host.ok_or(PairingUriError::Missing("host"))?.to_owned(),
            port: parse_port(port.ok_or(PairingUriError::Missing("port"))?)?,
            fingerprint: fp.ok_or(PairingUriError::Missing("fp"))?.to_owned(),
            secret: secret.ok_or(PairingUriError::Missing("s"))?.to_owned(),
        };
        uri.validate()?;
        Ok(uri)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PairingUri {
        PairingUri {
            server_id: "0123456789abcdef0123456789abcdef".into(),
            host: "192.168.1.20".into(),
            port: 47890,
            fingerprint: "A".repeat(43),
            secret: "c2VjcmV0LXZhbHVlLWZvci10ZXN0cw".into(),
        }
    }

    #[test]
    fn round_trips() {
        let uri = sample();
        let text = uri.to_uri().unwrap();
        assert!(text.starts_with("cabpilot://pair?v=1&id=0123"));
        assert_eq!(PairingUri::parse(&text).unwrap(), uri);
    }

    #[test]
    fn ipv6_hosts_keep_their_brackets() {
        let mut uri = sample();
        uri.host = "[fe80::1%12]".into();
        assert_eq!(PairingUri::parse(&uri.to_uri().unwrap()).unwrap(), uri);
    }

    #[test]
    fn parameter_order_does_not_matter_and_unknown_keys_are_ignored() {
        let text = "cabpilot://pair?s=abc&future=1&fp=".to_owned()
            + &"B".repeat(43)
            + "&port=1&host=h&id="
            + &"0".repeat(32)
            + "&v=1";
        let uri = PairingUri::parse(&text).unwrap();
        assert_eq!(uri.port, 1);
        assert_eq!(uri.secret, "abc");
    }

    #[test]
    fn rejects_malformed_links() {
        let good = sample().to_uri().unwrap();
        let cases = [
            ("https://example.com", PairingUriError::NotAPairingLink),
            (
                &good.replace("v=1", "v=2"),
                PairingUriError::UnsupportedVersion,
            ),
            (
                &good.replace("&port=47890", ""),
                PairingUriError::Missing("port"),
            ),
            (
                &good.replace("port=47890", "port=0"),
                PairingUriError::Invalid("port"),
            ),
            (
                &good.replace("port=47890", "port=99999"),
                PairingUriError::Invalid("port"),
            ),
            (
                &good.replace("host=192.168.1.20", "host=a/b"),
                PairingUriError::Invalid("host"),
            ),
            (
                &good.replace("id=0123", "id=ZZZZ"),
                PairingUriError::Invalid("id"),
            ),
            (&format!("{good}&s=again"), PairingUriError::Duplicate("s")),
            (
                &good.replace("fp=A", "fp=!"),
                PairingUriError::Invalid("fp"),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(PairingUri::parse(text), Err(expected), "{text}");
        }
    }

    #[test]
    fn host_cannot_smuggle_another_parameter() {
        let mut uri = sample();
        uri.host = "evil&s=x".into();
        assert_eq!(uri.to_uri(), Err(PairingUriError::Invalid("host")));
    }

    /// The same file the Kotlin client tests, so both parse links identically.
    #[test]
    fn shared_fixture_cases_behave_as_recorded() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/protocol/fixtures/pairing-links.json"
        ))
        .unwrap();
        let (valid, invalid) = (
            fixture["valid"].as_array().unwrap(),
            fixture["invalid"].as_array().unwrap(),
        );
        assert!(valid.len() >= 4 && invalid.len() >= 12);
        for case in valid {
            let link = case["link"].as_str().unwrap();
            let parsed =
                PairingUri::parse(link).unwrap_or_else(|e| panic!("{}: {e}", case["name"]));
            let expect = &case["expect"];
            assert_eq!(
                parsed.server_id,
                expect["serverId"].as_str().unwrap(),
                "{}",
                case["name"]
            );
            assert_eq!(
                parsed.host,
                expect["host"].as_str().unwrap(),
                "{}",
                case["name"]
            );
            assert_eq!(
                u64::from(parsed.port),
                expect["port"].as_u64().unwrap(),
                "{}",
                case["name"]
            );
            assert_eq!(
                parsed.fingerprint,
                expect["fingerprint"].as_str().unwrap(),
                "{}",
                case["name"]
            );
            assert_eq!(
                parsed.secret,
                expect["secret"].as_str().unwrap(),
                "{}",
                case["name"]
            );
        }
        for case in invalid {
            let link = case["link"].as_str().unwrap();
            let error = PairingUri::parse(link).expect_err(case["name"].as_str().unwrap());
            assert_eq!(
                error.code(),
                case["error"].as_str().unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn debug_hides_the_secret() {
        assert!(!format!("{:?}", sample()).contains("c2VjcmV0"));
    }
}
