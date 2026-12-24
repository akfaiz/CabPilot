//! Protecting the server's private key at rest.
//!
//! On Windows the key is sealed with DPAPI for the current user, so a copy of
//! the file on another account or machine is useless. On Linux the key is kept
//! as it is, in a file only the user can read, like an SSH key. The trait keeps
//! the rest of the server independent of the platform.

use std::io;

pub trait KeyProtector: Send + Sync {
    fn protect(&self, plain: &[u8]) -> io::Result<Vec<u8>>;
    fn unprotect(&self, sealed: &[u8]) -> io::Result<Vec<u8>>;
}

/// Stores the key as it is, protected by the file's permissions only. For Linux
/// and tests; the desktop app must not use it on Windows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unprotected;

impl KeyProtector for Unprotected {
    fn protect(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
        Ok(plain.to_vec())
    }

    fn unprotect(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
        Ok(sealed.to_vec())
    }
}

#[cfg(windows)]
pub use dpapi::Dpapi;

#[cfg(windows)]
mod dpapi {
    use std::io;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    use super::KeyProtector;

    /// Extra secret mixed into the encryption so another program running as the
    /// same user cannot decrypt the file with a bare `CryptUnprotectData` call.
    /// This is an obstacle, not a boundary against code running as the user.
    const ENTROPY: &[u8] = b"CabPilot.server-key.v1";

    /// Windows Data Protection API, scoped to the current user.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Dpapi;

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr().cast_mut(),
        }
    }

    /// Copy an output blob and free the system allocation.
    ///
    /// # Safety
    /// `out` must have been filled in by a successful DPAPI call.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: DPAPI returned `cbData` valid bytes at `pbData`.
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        // SAFETY: the buffer was allocated by DPAPI with LocalAlloc and is freed once.
        unsafe { LocalFree(out.pbData.cast()) };
        bytes
    }

    impl KeyProtector for Dpapi {
        fn protect(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
            let (input, entropy) = (blob(plain), blob(ENTROPY));
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: null_mut(),
            };
            // SAFETY: all pointers refer to live locals; the output is released by `take`.
            let ok = unsafe {
                CryptProtectData(
                    &input,
                    null(),
                    &entropy,
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the call above succeeded.
            Ok(unsafe { take(out) })
        }

        fn unprotect(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
            let (input, entropy) = (blob(sealed), blob(ENTROPY));
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: null_mut(),
            };
            // SAFETY: as in `protect`.
            let ok = unsafe {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    &entropy,
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the call above succeeded.
            Ok(unsafe { take(out) })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn round_trips_and_does_not_store_plaintext() {
            let secret = b"not a real key, but long enough to search for in the sealed bytes";
            let sealed = Dpapi.protect(secret).unwrap();
            assert!(
                !sealed
                    .windows(16)
                    .any(|w| secret.windows(16).any(|s| s == w))
            );
            assert_eq!(Dpapi.unprotect(&sealed).unwrap(), secret);
        }

        #[test]
        fn rejects_tampered_data() {
            let mut sealed = Dpapi.protect(b"payload payload payload").unwrap();
            let middle = sealed.len() / 2;
            sealed[middle] ^= 0xff;
            assert!(Dpapi.unprotect(&sealed).is_err());
        }
    }
}
