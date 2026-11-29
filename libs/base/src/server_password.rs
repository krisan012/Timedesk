//! TimeDesk server password: the third way into a TimeDesk Host (the shop
//! server), next to the one-time code and the permanent password that only
//! Timelapse HQ knows.
//!
//! - It opens the server only from the same LAN; the check is on the address
//!   the connection comes from (`crate::shop::is_lan_ip`).
//! - It has no rules beyond "at least one character". Shops pick something
//!   easy to remember.
//! - Until someone sets it, it is [`DEFAULT_SERVER_PASSWORD`]. Whoever opens
//!   the server with the default is asked to set their own.
//!
//! Stored in the option [`OPTION_SERVER_PASSWORD`], encrypted with the same
//! machine key as other stored passwords. An empty option means "still the
//! default".

use hbb_common::password_security::{decrypt_str_or_original, encrypt_str_or_original};

/// Config option holding the encrypted server password; empty = default.
pub const OPTION_SERVER_PASSWORD: &str = "timedesk-server-password";
/// The server password before anyone sets one.
pub const DEFAULT_SERVER_PASSWORD: &str = "1";
/// Longest server password, the limit for every stored password.
pub const MAX_LEN: usize = hbb_common::config::ENCRYPT_MAX_LEN;

const ENC_VERSION: &str = "00";

/// The server password stored as `stored`, or the default when nothing is
/// stored. A value that can no longer be decrypted (the machine key changed)
/// falls back to the default so the shop is not locked out.
pub fn from_stored(stored: &str) -> String {
    if stored.is_empty() {
        return DEFAULT_SERVER_PASSWORD.to_owned();
    }
    let (plain, decrypted, _) = decrypt_str_or_original(stored, ENC_VERSION);
    if !decrypted || plain.is_empty() {
        return DEFAULT_SERVER_PASSWORD.to_owned();
    }
    plain
}

/// True while nobody has set a server password.
/// Choosing "1" on purpose counts as set. A value that can't be decrypted
/// counts as not set, matching [`from_stored`].
pub fn is_default(stored: &str) -> bool {
    if stored.is_empty() {
        return true;
    }
    let (plain, decrypted, _) = decrypt_str_or_original(stored, ENC_VERSION);
    !decrypted || plain.is_empty()
}

/// Checks a new server password and returns the value to store, or the reason
/// it can't be used, for the person who typed it.
pub fn to_stored(password: &str) -> Result<String, String> {
    if password.is_empty() {
        return Err("Type at least one character.".to_owned());
    }
    if password.chars().count() > MAX_LEN {
        return Err(format!("Use at most {} characters.", MAX_LEN));
    }
    let stored = encrypt_str_or_original(password, ENC_VERSION, MAX_LEN);
    if stored.is_empty() || stored == password {
        return Err("Couldn't save the password. Try again.".to_owned());
    }
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_until_set() {
        assert_eq!(from_stored(""), "1");
        assert!(is_default(""));
    }

    #[test]
    fn round_trip_any_password() {
        for pw in ["x", "1", "shop 24/7", "ñandú"] {
            let stored = to_stored(pw).unwrap();
            assert_ne!(stored, pw, "stored in the clear");
            assert_eq!(from_stored(&stored), pw);
            // Choosing "1" on purpose still counts as set: no more prompts.
            assert!(!is_default(&stored));
        }
    }

    #[test]
    fn rejects_empty_and_too_long() {
        assert!(to_stored("").is_err());
        assert!(to_stored(&"a".repeat(MAX_LEN + 1)).is_err());
        assert!(to_stored(&"a".repeat(MAX_LEN)).is_ok());
    }

    #[test]
    fn unreadable_value_falls_back_to_default() {
        assert_eq!(from_stored("00not-really-encrypted"), "1");
        assert_eq!(from_stored("plain"), "1");
    }
}
