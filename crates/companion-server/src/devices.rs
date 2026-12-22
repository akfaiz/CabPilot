//! Paired devices and their credentials.
//!
//! A credential is 256 random bits shown to the device once. The server keeps
//! only its SHA-256, so a stolen `devices.json` cannot be used to connect.
//! Because the token is already uniformly random, a plain hash is enough; a
//! password hash would only add cost.
//!
//! Rotation keeps the previous credential valid until the new one is used for
//! the first time. If the device crashes after the server rotated but before it
//! saved the new token, it can still reconnect with the old one.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq as _;
use tokio::sync::broadcast;

use crate::util::{base64url, hex, now_ms, random, sha256};

/// Prefix that makes leaked tokens recognizable to secret scanners.
const TOKEN_PREFIX: &str = "cpt_";
const TOKEN_LEN: usize = TOKEN_PREFIX.len() + 43;
pub const MAX_DEVICES: usize = 16;
const MAX_NAME_CHARS: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredDevice {
    id: String,
    name: String,
    /// Hex SHA-256 of the current token.
    verifier: String,
    /// Hex SHA-256 of the token before the last rotation, until the new one is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_verifier: Option<String>,
    created_ms: u64,
    last_seen_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct StoreFile {
    version: u32,
    devices: Vec<StoredDevice>,
}

/// What the administrator sees. Never includes a verifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub created_ms: u64,
    pub last_seen_ms: u64,
    /// A live stream of this device is open now.
    pub connected: bool,
}

/// Held for as long as one of a device's live streams is open.
#[derive(Debug)]
pub struct StreamPresence {
    registry: Arc<DeviceRegistry>,
    id: String,
}

impl Drop for StreamPresence {
    fn drop(&mut self) {
        self.registry.stream_closed(&self.id);
    }
}

#[derive(Debug)]
pub enum DeviceError {
    Io(io::Error),
    Corrupt,
    TooManyDevices,
    UnknownDevice,
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "device registry I/O error: {error}"),
            Self::Corrupt => write!(f, "the device registry file is damaged"),
            Self::TooManyDevices => write!(
                f,
                "the maximum number of paired devices ({MAX_DEVICES}) is reached; revoke one first"
            ),
            Self::UnknownDevice => write!(f, "no such device"),
        }
    }
}

impl std::error::Error for DeviceError {}

impl From<io::Error> for DeviceError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct DeviceRegistry {
    path: Option<PathBuf>,
    devices: Mutex<Vec<StoredDevice>>,
    revoked: broadcast::Sender<String>,
    /// Open live streams of each device.
    streams: Mutex<HashMap<String, usize>>,
}

impl fmt::Debug for DeviceRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceRegistry")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect::<String>()
        .trim()
        .to_owned();
    if cleaned.is_empty() {
        "Unnamed device".to_owned()
    } else {
        cleaned
    }
}

fn new_token() -> String {
    format!("{TOKEN_PREFIX}{}", base64url(&random::<32>()))
}

fn verifier_of(token: &str) -> String {
    hex(&sha256(token.as_bytes()))
}

impl DeviceRegistry {
    /// A registry kept only in memory.
    pub fn in_memory() -> Self {
        Self::with(None, Vec::new())
    }

    /// Load the registry from `path`, or start empty if the file does not exist.
    /// A damaged file is an error: starting empty would silently drop every pairing.
    pub fn open(path: PathBuf) -> Result<Self, DeviceError> {
        let devices = match fs::read(&path) {
            Ok(bytes) => {
                let file: StoreFile =
                    serde_json::from_slice(&bytes).map_err(|_| DeviceError::Corrupt)?;
                if file.version != 1 {
                    return Err(DeviceError::Corrupt);
                }
                file.devices
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self::with(Some(path), devices))
    }

    fn with(path: Option<PathBuf>, devices: Vec<StoredDevice>) -> Self {
        Self {
            path,
            devices: Mutex::new(devices),
            revoked: broadcast::channel(16).0,
            streams: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<StoredDevice>> {
        // A panic while holding the lock cannot leave the list half-edited in a
        // way that matters more than refusing service, so continue.
        self.devices
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn save(&self, devices: &[StoredDevice]) -> Result<(), DeviceError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(&StoreFile {
            version: 1,
            devices: devices.to_vec(),
        })
        .map_err(|_| DeviceError::Corrupt)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Register a new device and return its id and the token (shown once).
    pub fn add(&self, name: &str) -> Result<(String, String), DeviceError> {
        let mut devices = self.lock();
        if devices.len() >= MAX_DEVICES {
            return Err(DeviceError::TooManyDevices);
        }
        let (id, token) = (hex(&random::<8>()), new_token());
        let now = now_ms();
        let mut updated = devices.clone();
        updated.push(StoredDevice {
            id: id.clone(),
            name: clean_name(name),
            verifier: verifier_of(&token),
            previous_verifier: None,
            created_ms: now,
            last_seen_ms: now,
        });
        self.save(&updated)?;
        *devices = updated;
        Ok((id, token))
    }

    /// Which device owns `token`, if any. Compares in constant time.
    pub fn authenticate(&self, token: &str) -> Option<String> {
        if token.len() != TOKEN_LEN || !token.starts_with(TOKEN_PREFIX) {
            return None;
        }
        let presented = verifier_of(token);
        let mut devices = self.lock();
        let mut found = None;
        for (index, device) in devices.iter().enumerate() {
            let current: bool = device
                .verifier
                .as_bytes()
                .ct_eq(presented.as_bytes())
                .into();
            let previous: bool = device
                .previous_verifier
                .as_deref()
                .is_some_and(|old| old.as_bytes().ct_eq(presented.as_bytes()).into());
            if current || previous {
                found = Some((index, current));
            }
        }
        let (index, used_current) = found?;
        devices[index].last_seen_ms = now_ms();
        let id = devices[index].id.clone();
        if used_current && devices[index].previous_verifier.is_some() {
            // The new credential arrived safely; the old one can go.
            devices[index].previous_verifier = None;
            let snapshot = devices.clone();
            let _ = self.save(&snapshot);
        }
        Some(id)
    }

    /// Issue a new token for `id`. The old one keeps working until the new one is used.
    pub fn rotate(&self, id: &str) -> Result<String, DeviceError> {
        let mut devices = self.lock();
        let mut updated = devices.clone();
        let device = updated
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or(DeviceError::UnknownDevice)?;
        let token = new_token();
        let replaced = std::mem::replace(&mut device.verifier, verifier_of(&token));
        // A previous one still stored means `replaced` never arrived, so the device holds the older one.
        device.previous_verifier.get_or_insert(replaced);
        self.save(&updated)?;
        *devices = updated;
        Ok(token)
    }

    /// Remove a device and tell every open stream of that device to close.
    pub fn revoke(&self, id: &str) -> Result<(), DeviceError> {
        let mut devices = self.lock();
        let updated: Vec<_> = devices.iter().filter(|d| d.id != id).cloned().collect();
        if updated.len() == devices.len() {
            return Err(DeviceError::UnknownDevice);
        }
        self.save(&updated)?;
        *devices = updated;
        let _ = self.revoked.send(id.to_owned());
        Ok(())
    }

    /// Count a live stream of `id` as open until the returned value is dropped.
    pub fn streaming(self: &Arc<Self>, id: &str) -> StreamPresence {
        *self.open_streams().entry(id.to_owned()).or_default() += 1;
        StreamPresence {
            registry: Arc::clone(self),
            id: id.to_owned(),
        }
    }

    /// The device was there until now, which "last seen" keeps across restarts.
    fn stream_closed(&self, id: &str) {
        {
            let mut streams = self.open_streams();
            if let Some(open) = streams.get_mut(id) {
                *open -= 1;
                if *open == 0 {
                    streams.remove(id);
                }
            }
        }
        let mut devices = self.lock();
        if let Some(device) = devices.iter_mut().find(|d| d.id == id) {
            device.last_seen_ms = now_ms();
            let snapshot = devices.clone();
            let _ = self.save(&snapshot);
        }
    }

    fn open_streams(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.streams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.lock().iter().any(|d| d.id == id)
    }

    pub fn list(&self) -> Vec<DeviceInfo> {
        let connected: Vec<String> = self.open_streams().keys().cloned().collect();
        self.lock()
            .iter()
            .map(|d| DeviceInfo {
                id: d.id.clone(),
                name: d.name.clone(),
                created_ms: d.created_ms,
                last_seen_ms: d.last_seen_ms,
                connected: connected.contains(&d.id),
            })
            .collect()
    }

    /// Ids of devices as they are revoked.
    pub fn subscribe_revocations(&self) -> broadcast::Receiver<String> {
        self.revoked.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_connected_while_any_of_its_streams_is_open() {
        let registry = Arc::new(DeviceRegistry::in_memory());
        let (id, _) = registry.add("Tablet").unwrap();
        assert!(!registry.list()[0].connected);
        let (first, second) = (registry.streaming(&id), registry.streaming(&id));
        assert!(registry.list()[0].connected);
        drop(first);
        assert!(registry.list()[0].connected);
        let before = now_ms();
        drop(second);
        let device = registry.list().remove(0);
        assert!(!device.connected);
        assert!(device.last_seen_ms >= before);
    }

    fn temp_file(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cabpilot-test-{name}-{}", hex(&random::<6>())));
        fs::create_dir_all(&dir).unwrap();
        dir.join("devices.json")
    }

    #[test]
    fn a_token_authenticates_only_its_own_device() {
        let registry = DeviceRegistry::in_memory();
        let (a, token_a) = registry.add("Tablet").unwrap();
        let (b, token_b) = registry.add("Phone").unwrap();
        assert_eq!(registry.authenticate(&token_a), Some(a));
        assert_eq!(registry.authenticate(&token_b), Some(b));
        assert_eq!(
            registry.authenticate("cpt_notatokennotatokennotatokennotatokennot"),
            None
        );
        assert_eq!(registry.authenticate(""), None);
        assert_eq!(registry.authenticate(&token_a[..token_a.len() - 1]), None);
        assert_eq!(registry.authenticate(&format!("{token_a}x")), None);
    }

    #[test]
    fn tokens_are_unique_prefixed_and_high_entropy_looking() {
        let registry = DeviceRegistry::in_memory();
        let tokens: std::collections::HashSet<_> = (0..10)
            .map(|i| registry.add(&format!("d{i}")).unwrap().1)
            .collect();
        assert_eq!(tokens.len(), 10);
        assert!(
            tokens
                .iter()
                .all(|t| t.starts_with("cpt_") && t.len() == TOKEN_LEN)
        );
    }

    #[test]
    fn the_file_holds_no_token_only_hashes() {
        let path = temp_file("no-token");
        let registry = DeviceRegistry::open(path.clone()).unwrap();
        let (_, token) = registry.add("Tablet").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains(&token));
        assert!(text.contains(&verifier_of(&token)));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn devices_and_credentials_survive_a_restart() {
        let path = temp_file("restart");
        let (id, token) = DeviceRegistry::open(path.clone())
            .unwrap()
            .add("Tablet")
            .unwrap();
        let reopened = DeviceRegistry::open(path.clone()).unwrap();
        assert_eq!(reopened.authenticate(&token), Some(id));
        assert_eq!(reopened.list().len(), 1);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn revoking_removes_access_notifies_streams_and_persists() {
        let path = temp_file("revoke");
        let registry = DeviceRegistry::open(path.clone()).unwrap();
        let (id, token) = registry.add("Tablet").unwrap();
        let mut revocations = registry.subscribe_revocations();
        registry.revoke(&id).unwrap();
        assert_eq!(registry.authenticate(&token), None);
        assert_eq!(revocations.try_recv().unwrap(), id);
        assert!(
            DeviceRegistry::open(path.clone())
                .unwrap()
                .list()
                .is_empty()
        );
        assert!(matches!(
            registry.revoke(&id),
            Err(DeviceError::UnknownDevice)
        ));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn rotation_replaces_the_token_but_tolerates_a_lost_response() {
        let registry = DeviceRegistry::in_memory();
        let (id, old) = registry.add("Tablet").unwrap();
        let new = registry.rotate(&id).unwrap();
        assert_ne!(old, new);
        // The device never received `new`: the old token still works...
        assert_eq!(registry.authenticate(&old), Some(id.clone()));
        // ...until the new one is used once.
        assert_eq!(registry.authenticate(&new), Some(id));
        assert_eq!(registry.authenticate(&old), None);
    }

    #[test]
    fn two_lost_responses_in_a_row_do_not_lock_the_device_out() {
        let registry = DeviceRegistry::in_memory();
        let (id, old) = registry.add("Tablet").unwrap();
        let lost = registry.rotate(&id).unwrap();
        assert_eq!(registry.authenticate(&old), Some(id.clone()));
        let _lost_again = registry.rotate(&id).unwrap();
        assert_eq!(registry.authenticate(&old), Some(id));
        assert_eq!(registry.authenticate(&lost), None);
    }

    #[test]
    fn the_device_limit_is_enforced() {
        let registry = DeviceRegistry::in_memory();
        for i in 0..MAX_DEVICES {
            registry.add(&format!("d{i}")).unwrap();
        }
        assert!(matches!(
            registry.add("one too many"),
            Err(DeviceError::TooManyDevices)
        ));
    }

    #[test]
    fn names_are_cleaned() {
        let registry = DeviceRegistry::in_memory();
        registry.add("  Pixel\u{0}\n Tablet  ").unwrap();
        registry.add("").unwrap();
        registry.add(&"x".repeat(500)).unwrap();
        let names: Vec<_> = registry.list().into_iter().map(|d| d.name).collect();
        assert_eq!(names[0], "Pixel Tablet");
        assert_eq!(names[1], "Unnamed device");
        assert_eq!(names[2].chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn a_damaged_file_is_an_error_not_an_empty_registry() {
        let path = temp_file("damaged");
        fs::write(&path, b"{ not json").unwrap();
        assert!(matches!(
            DeviceRegistry::open(path.clone()),
            Err(DeviceError::Corrupt)
        ));
        fs::write(&path, br#"{"version":9,"devices":[]}"#).unwrap();
        assert!(matches!(
            DeviceRegistry::open(path.clone()),
            Err(DeviceError::Corrupt)
        ));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
