//! Stores the logins (the Twitch token, the Discord bot token) safely.
//!
//! * Windows: in a file encrypted with DPAPI, bound to the Windows user account.
//! * macOS and Linux: in the system's keychain (Keychain Services, or the Secret Service of
//!   GNOME Keyring / KWallet), under the file's name. Older versions kept these files unencrypted;
//!   such a file is moved into the keychain on first read and deleted. Where no keychain is
//!   available (a Linux without a Secret Service), it falls back to a file only the owner can read.
#![allow(unsafe_code, reason = "Win32 calls; every unsafe block is a single FFI call")]

use std::path::Path;

#[cfg(windows)]
fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&raw const input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &raw mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(v)
    }
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&raw const input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &raw mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(v)
    }
}

/// Saves a secret under `path`.
pub fn save(path: &Path, data: &[u8]) -> Result<(), String> {
    #[cfg(windows)]
    {
        let data = protect(data).ok_or("it could not be encrypted")?;
        write_file(path, &data)
    }
    #[cfg(not(windows))]
    {
        match keychain::set(path, data) {
            Ok(()) => {
                // Gone from the disk now that the keychain has it (an older version's file).
                let _ = std::fs::remove_file(path);
                Ok(())
            }
            Err(e) => {
                log::warn!("no keychain ({e}): {} is kept in a file only you can read", file_name(path));
                write_file(path, data)
            }
        }
    }
}

/// The secret saved under `path`, if there is one.
pub fn load(path: &Path) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        unprotect(&std::fs::read(path).ok()?)
    }
    #[cfg(not(windows))]
    {
        if let Some(data) = keychain::get(path) {
            return Some(data);
        }
        // An unencrypted file from an older version (or the no-keychain fallback):
        // move it into the keychain when there is one.
        let data = std::fs::read(path).ok()?;
        if keychain::set(path, &data).is_ok() {
            let _ = std::fs::remove_file(path);
            log::info!("{} moved into the system keychain", file_name(path));
        }
        Some(data)
    }
}

/// Forgets the secret saved under `path`.
pub fn delete(path: &Path) {
    #[cfg(not(windows))]
    keychain::delete(path);
    let _ = std::fs::remove_file(path);
}

#[cfg(not(windows))]
fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Write next to the file and swap, so a crash never leaves half a file. The file is created
/// readable by its owner only, from the start.
fn write_file(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&tmp)
        .and_then(|mut f| f.write_all(data))
        .and_then(|()| {
            owner_only(&tmp);
            std::fs::rename(&tmp, path)
        })
        .map_err(|e| e.to_string())
}

/// Keeps other users of the machine out of a file (macOS and Linux; on Windows the user's
/// profile folder already does).
pub fn owner_only(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// The system keychain. Tests never touch the real one: they use the file fallback, except
/// the ignored `keychain_round_trip`.
#[cfg(not(windows))]
mod keychain {
    use std::path::Path;

    const SERVICE: &str = "de.snaketech.immersivechat";

    #[cfg(not(test))]
    fn entry(path: &Path) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, &super::file_name(path)).map_err(|e| e.to_string())
    }

    #[cfg(test)]
    fn entry(path: &Path) -> Result<keyring::Entry, String> {
        if std::env::var_os("IMMERSIVE_CHAT_TEST_KEYCHAIN").is_none() {
            return Err("not in tests".into());
        }
        keyring::Entry::new(&format!("{SERVICE}.test"), &super::file_name(path)).map_err(|e| e.to_string())
    }

    pub fn set(path: &Path, data: &[u8]) -> Result<(), String> {
        entry(path)?.set_secret(data).map_err(|e| e.to_string())
    }

    pub fn get(path: &Path) -> Option<Vec<u8>> {
        match entry(path).ok()?.get_secret() {
            Ok(data) => Some(data),
            Err(keyring::Error::NoEntry) => None,
            Err(e) => {
                log::warn!("keychain: {e}");
                None
            }
        }
    }

    pub fn delete(path: &Path) {
        if let Ok(e) = entry(path) {
            let _ = e.delete_credential();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_delete() {
        let dir = std::env::temp_dir().join(format!("ic-secret-{}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap_or_default();
        let path = dir.join("test-token.bin");
        assert_eq!(load(&path), None);
        assert_eq!(save(&path, b"secret"), Ok(()));
        assert_eq!(load(&path).as_deref(), Some(&b"secret"[..]));
        #[cfg(windows)]
        assert_ne!(std::fs::read(&path).unwrap_or_default(), b"secret", "encrypted on disk");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).map(|m| m.permissions().mode() & 0o777).unwrap_or_default();
            assert_eq!(mode, 0o600, "only the owner may read the fallback file");
        }
        delete(&path);
        assert_eq!(load(&path), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Against the real keychain: `IMMERSIVE_CHAT_TEST_KEYCHAIN=1 cargo test keychain -- --ignored`
    /// (macOS and Linux; uses its own entry, never the app's).
    #[cfg(not(windows))]
    #[test]
    #[ignore = "uses the system keychain"]
    fn keychain_round_trip() {
        let dir = std::env::temp_dir().join(format!("ic-keychain-{}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap_or_default();
        let path = dir.join("keychain-test.bin");
        // A plain file from an older version moves into the keychain.
        std::fs::write(&path, b"old").unwrap_or_default();
        assert_eq!(load(&path).as_deref(), Some(&b"old"[..]));
        assert!(!path.exists(), "the plain file is gone once the keychain has it");
        assert_eq!(load(&path).as_deref(), Some(&b"old"[..]));
        assert_eq!(save(&path, b"new"), Ok(()));
        assert_eq!(load(&path).as_deref(), Some(&b"new"[..]));
        delete(&path);
        assert_eq!(load(&path), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
