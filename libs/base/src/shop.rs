//! Shop pairing for LAN deployments.
//!
//! Timedesk ships to computer shops whose shop server and timer PCs
//! ("stations") share a LAN. Customers sit at the stations, often as local
//! admin and on diskless images that every station boots from, so nothing kept
//! on a station can be treated as secret, and being on the LAN must never be
//! enough to control another machine.
//!
//! Each shop therefore gets one Ed25519 signing key pair:
//!
//! * the shop **server** keeps the secret key ([`OPTION_SHOP_SECRET_KEY`]);
//! * every **station** keeps only the public key ([`OPTION_SHOP_PUBLIC_KEY`]).
//!   It is the same on every station, so it can be baked into a diskless
//!   image, and reading it gains nothing.
//!
//! Stations answer LAN discovery with the [shop tag](shop_tag), a hash of the
//! public key, so the server can pin its own stations and ignore everything
//! else. To log in, the server signs the station's ID together with the fresh
//! salt and challenge the station sent for this connection ([`sign_login`]).
//! The station checks the signature with its public key ([`verify_login`]) and
//! accepts it only from a LAN address. A signature can't be replayed (the
//! challenge is new each time) or reused on another station (the ID is
//! signed), and nobody without the secret key can make one.

use hbb_common::sha2::{Digest, Sha256};
use hbb_common::sodiumoxide::crypto::sign;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Shop server only: the shop's secret signing key, hex.
pub const OPTION_SHOP_SECRET_KEY: &str = "timedesk-shop-secret-key";
/// Server and stations: the shop's public key, hex. Not a secret.
pub const OPTION_SHOP_PUBLIC_KEY: &str = "timedesk-shop-public-key";
/// Shop server, local (UI) config: comma separated IDs of stations discovered
/// on the LAN with this shop's tag. Used to pin each one once and to decide
/// which peers get a signed login.
pub const OPTION_SHOP_PEERS: &str = "timedesk-shop-peers";

/// Shop server, local (UI) config: JSON map of station ID to the identity
/// public key (hex) seen the last time the server reached that station over a
/// connection the Timedesk server vouched for. Lets the shop server connect
/// straight over the LAN, still encrypted, while that server is unreachable.
pub const OPTION_SHOP_STATION_KEYS: &str = "timedesk-shop-station-keys";

/// TCP port a station listens on for its shop server's direct, encrypted LAN
/// connections (21120 by default). Separate from direct IP access (21118),
/// whose plain clients don't expect a key exchange.
pub fn shop_direct_port() -> u16 {
    (hbb_common::config::RENDEZVOUS_PORT + 4) as u16
}

/// Prefix of a shop login in `LoginRequest.password`. A normal password there
/// is a 32 byte SHA-256, so the two can't be confused.
pub const LOGIN_MAGIC: &[u8] = b"TDSHOP1:";

const TAG_CONTEXT: &[u8] = b"timedesk-shop-tag\0";
const LOGIN_CONTEXT: &[u8] = b"timedesk-shop-login\0";
/// Hex characters of the tag sent in discovery answers (64 bits).
const TAG_HEX_LEN: usize = 16;
/// Key in the JSON carried by `PeerDiscovery.misc`.
const MISC_SHOP_TAG: &str = "shop";

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

fn parse_public_key(public_key_hex: &str) -> Option<sign::PublicKey> {
    sign::PublicKey::from_slice(&from_hex(public_key_hex)?)
}

fn parse_secret_key(secret_key_hex: &str) -> Option<sign::SecretKey> {
    sign::SecretKey::from_slice(&from_hex(secret_key_hex)?)
}

/// A new shop key pair as `(public_key_hex, secret_key_hex)`.
pub fn generate_keypair() -> (String, String) {
    let (pk, sk) = sign::gen_keypair();
    (to_hex(&pk[..]), to_hex(&sk[..]))
}

/// The public key that belongs to a secret key, or `None` if it isn't one.
pub fn public_key_from_secret(secret_key_hex: &str) -> Option<String> {
    let sk = parse_secret_key(secret_key_hex)?;
    Some(to_hex(&sk.public_key()[..]))
}

/// True when the string is a valid shop public key.
pub fn is_valid_public_key(public_key_hex: &str) -> bool {
    parse_public_key(public_key_hex).is_some()
}

/// Public tag that identifies a shop in LAN discovery: a hash of the public
/// key. Empty for an invalid key.
pub fn shop_tag(public_key_hex: &str) -> String {
    let Some(pk) = parse_public_key(public_key_hex) else {
        return String::new();
    };
    let mut hasher = Sha256::new();
    hasher.update(TAG_CONTEXT);
    hasher.update(&pk[..]);
    let mut tag = to_hex(&hasher.finalize());
    tag.truncate(TAG_HEX_LEN);
    tag
}

fn login_message(station_id: &str, salt: &str, challenge: &str) -> Vec<u8> {
    let mut m = Vec::with_capacity(
        LOGIN_CONTEXT.len() + station_id.len() + salt.len() + challenge.len() + 2,
    );
    m.extend_from_slice(LOGIN_CONTEXT);
    m.extend_from_slice(station_id.as_bytes());
    m.push(0);
    m.extend_from_slice(salt.as_bytes());
    m.push(0);
    m.extend_from_slice(challenge.as_bytes());
    m
}

/// The shop server's login for one connection to `station_id`, signed over the
/// salt and challenge that station sent. Goes in `LoginRequest.password`.
pub fn sign_login(
    secret_key_hex: &str,
    station_id: &str,
    salt: &str,
    challenge: &str,
) -> Option<Vec<u8>> {
    if station_id.is_empty() || challenge.is_empty() {
        return None;
    }
    let sk = parse_secret_key(secret_key_hex)?;
    let sig = sign::sign_detached(&login_message(station_id, salt, challenge), &sk);
    let mut out = LOGIN_MAGIC.to_vec();
    out.extend_from_slice(&sig.to_bytes());
    Some(out)
}

/// True when `password` carries a shop login, valid or not.
pub fn is_shop_login(password: &[u8]) -> bool {
    password.starts_with(LOGIN_MAGIC)
}

/// Checks a shop login on the station `station_id` for the salt and challenge
/// it sent on this connection.
pub fn verify_login(
    public_key_hex: &str,
    station_id: &str,
    salt: &str,
    challenge: &str,
    password: &[u8],
) -> bool {
    if station_id.is_empty() || challenge.is_empty() {
        return false;
    }
    let Some(pk) = parse_public_key(public_key_hex) else {
        return false;
    };
    let Some(sig_bytes) = password.strip_prefix(LOGIN_MAGIC) else {
        return false;
    };
    let Ok(sig) = sign::Signature::from_bytes(sig_bytes) else {
        return false;
    };
    sign::verify_detached(&sig, &login_message(station_id, salt, challenge), &pk)
}

/// Options to save on the shop server.
pub fn server_options(secret_key_hex: &str) -> Result<Vec<(&'static str, String)>, String> {
    let pk = public_key_from_secret(secret_key_hex).ok_or("Not a valid shop secret key")?;
    Ok(vec![
        (OPTION_SHOP_SECRET_KEY, secret_key_hex.trim().to_lowercase()),
        (OPTION_SHOP_PUBLIC_KEY, pk),
    ])
}

/// Options to save on a station. The secret key is never among them.
pub fn station_options(public_key_hex: &str) -> Result<Vec<(&'static str, String)>, String> {
    if !is_valid_public_key(public_key_hex) {
        return Err("Not a valid shop public key".to_owned());
    }
    Ok(vec![
        (OPTION_SHOP_SECRET_KEY, String::new()),
        (OPTION_SHOP_PUBLIC_KEY, public_key_hex.trim().to_lowercase()),
    ])
}

/// Options that turn shop pairing off.
pub fn clear_options() -> Vec<(&'static str, String)> {
    vec![
        (OPTION_SHOP_SECRET_KEY, String::new()),
        (OPTION_SHOP_PUBLIC_KEY, String::new()),
    ]
}

/// `PeerDiscovery.misc` payload that advertises a station's shop tag.
pub fn encode_discovery_misc(tag: &str) -> String {
    if tag.is_empty() {
        return String::new();
    }
    hbb_common::serde_json::json!({ MISC_SHOP_TAG: tag }).to_string()
}

/// Shop tag from a `PeerDiscovery.misc` payload, or an empty string.
pub fn decode_discovery_misc(misc: &str) -> String {
    if misc.is_empty() {
        return String::new();
    }
    hbb_common::serde_json::from_str::<hbb_common::serde_json::Value>(misc)
        .ok()
        .and_then(|v| v.get(MISC_SHOP_TAG)?.as_str().map(str::to_owned))
        .filter(|t| t.len() == TAG_HEX_LEN && t.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_default()
}

/// True when two tags are both set and equal.
pub fn same_shop(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Parses an address as the connection layer prints it, tolerating an IPv6
/// zone (`fe80::1%eth0`) and surrounding brackets.
pub fn parse_ip(ip: &str) -> Option<IpAddr> {
    let ip = ip.trim().trim_start_matches('[').trim_end_matches(']');
    let ip = ip.split('%').next().unwrap_or(ip);
    ip.parse().ok()
}

/// True for an address that can only be on the local network: private IPv4
/// (10/8, 172.16/12, 192.168/16), IPv4 link-local, IPv6 unique-local and
/// link-local, including IPv4-mapped IPv6. Loopback, public and unspecified
/// addresses are not LAN.
pub fn is_lan_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_lan_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_lan_v4(&v4);
            }
            is_lan_v6(v6)
        }
    }
}

fn is_lan_v4(v4: &Ipv4Addr) -> bool {
    v4.is_private() || v4.is_link_local()
}

fn is_lan_v6(v6: &Ipv6Addr) -> bool {
    let first = v6.segments()[0];
    // fc00::/7 unique local, fe80::/10 link local
    (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
}

/// [`is_lan_ip`] for an address string; unparsable means not LAN.
pub fn is_lan_ip_str(ip: &str) -> bool {
    parse_ip(ip).map_or(false, |ip| is_lan_ip(&ip))
}

/// Parses [`OPTION_SHOP_STATION_KEYS`]; anything malformed is dropped.
pub fn parse_station_keys(s: &str) -> std::collections::BTreeMap<String, String> {
    hbb_common::serde_json::from_str::<std::collections::BTreeMap<String, String>>(s)
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, pk)| !id.is_empty() && from_hex(pk).map_or(false, |b| b.len() == 32))
        .collect()
}

/// Serializes [`OPTION_SHOP_STATION_KEYS`].
pub fn encode_station_keys(keys: &std::collections::BTreeMap<String, String>) -> String {
    hbb_common::serde_json::to_string(keys).unwrap_or_default()
}

/// Hex form of a 32 byte identity key, or `None` for any other length.
pub fn identity_key_hex(pk: &[u8]) -> Option<String> {
    (pk.len() == 32).then(|| to_hex(pk))
}

/// The 32 byte identity key from its hex form.
pub fn identity_key_bytes(pk_hex: &str) -> Option<[u8; 32]> {
    let v = from_hex(pk_hex)?;
    std::convert::TryInto::try_into(v).ok()
}

/// Parses the comma separated [`OPTION_SHOP_PEERS`] list.
pub fn parse_peer_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATION: &str = "123456789";
    const SALT: &str = "salt-abc";
    const CHALLENGE: &str = "x7Kp2q";

    #[test]
    fn keypair_round_trip() {
        let (pk, sk) = generate_keypair();
        assert_eq!(pk.len(), 64);
        assert_eq!(sk.len(), 128);
        assert_eq!(public_key_from_secret(&sk).as_deref(), Some(pk.as_str()));
        assert!(is_valid_public_key(&pk));
        assert!(!is_valid_public_key(&sk));
        assert!(!is_valid_public_key("not hex"));
        assert!(public_key_from_secret(&pk).is_none());
    }

    #[test]
    fn signed_login_verifies_only_for_its_station_and_challenge() {
        let (pk, sk) = generate_keypair();
        let login = sign_login(&sk, STATION, SALT, CHALLENGE).unwrap();
        assert!(is_shop_login(&login));
        assert!(verify_login(&pk, STATION, SALT, CHALLENGE, &login));

        // Replayed on a later connection (new challenge or salt).
        assert!(!verify_login(&pk, STATION, SALT, "other1", &login));
        assert!(!verify_login(&pk, STATION, "other-salt", CHALLENGE, &login));
        // Reused on another station.
        assert!(!verify_login(&pk, "987654321", SALT, CHALLENGE, &login));
        // Checked against another shop's key.
        let (other_pk, other_sk) = generate_keypair();
        assert!(!verify_login(&other_pk, STATION, SALT, CHALLENGE, &login));
        let forged = sign_login(&other_sk, STATION, SALT, CHALLENGE).unwrap();
        assert!(!verify_login(&pk, STATION, SALT, CHALLENGE, &forged));
    }

    #[test]
    fn malformed_logins_are_rejected() {
        let (pk, sk) = generate_keypair();
        let mut login = sign_login(&sk, STATION, SALT, CHALLENGE).unwrap();
        let last = login.len() - 1;
        login[last] ^= 1;
        assert!(!verify_login(&pk, STATION, SALT, CHALLENGE, &login));
        assert!(!verify_login(&pk, STATION, SALT, CHALLENGE, LOGIN_MAGIC));
        assert!(!verify_login(&pk, STATION, SALT, CHALLENGE, b""));
        assert!(!verify_login(&pk, STATION, SALT, CHALLENGE, &[0u8; 32]));
        assert!(!verify_login("", STATION, SALT, CHALLENGE, &login));
        assert!(!verify_login(&pk, "", SALT, CHALLENGE, &login));
        assert!(!is_shop_login(&[0u8; 32]));
        assert!(sign_login(&pk, STATION, SALT, CHALLENGE).is_none());
        assert!(sign_login(&sk, "", SALT, CHALLENGE).is_none());
    }

    #[test]
    fn options_for_each_role() {
        let (pk, sk) = generate_keypair();
        let server = server_options(&sk).unwrap();
        assert!(server.contains(&(OPTION_SHOP_SECRET_KEY, sk.clone())));
        assert!(server.contains(&(OPTION_SHOP_PUBLIC_KEY, pk.clone())));

        let station = station_options(&pk.to_uppercase()).unwrap();
        assert!(station.contains(&(OPTION_SHOP_PUBLIC_KEY, pk.clone())));
        assert!(station.contains(&(OPTION_SHOP_SECRET_KEY, String::new())));
        assert!(station.iter().all(|(_, v)| !v.contains(&sk)));

        assert!(server_options(&pk).is_err());
        assert!(station_options(&sk).is_err());
        assert!(station_options("").is_err());
        assert!(clear_options().iter().all(|(_, v)| v.is_empty()));
    }

    #[test]
    fn tag_is_stable_short_hex_and_key_dependent() {
        let (pk, _) = generate_keypair();
        let (other, _) = generate_keypair();
        let t = shop_tag(&pk);
        assert_eq!(t.len(), TAG_HEX_LEN);
        assert!(t.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(t, shop_tag(&pk.to_uppercase()));
        assert_ne!(t, shop_tag(&other));
        assert_eq!(shop_tag(""), "");
        assert_eq!(shop_tag("zz"), "");
    }

    #[test]
    fn discovery_misc_round_trip() {
        let (pk, _) = generate_keypair();
        let tag = shop_tag(&pk);
        assert_eq!(decode_discovery_misc(&encode_discovery_misc(&tag)), tag);
        assert_eq!(encode_discovery_misc(""), "");
        assert_eq!(decode_discovery_misc(""), "");
        assert_eq!(decode_discovery_misc("not json"), "");
        assert_eq!(decode_discovery_misc(r#"{"shop":1}"#), "");
        assert_eq!(decode_discovery_misc(r#"{"shop":"zzzzzzzzzzzzzzzz"}"#), "");
        assert_eq!(decode_discovery_misc(r#"{"shop":"abc"}"#), "");
        assert!(same_shop(&tag, &tag.to_uppercase()));
        assert!(!same_shop("", ""));
    }

    #[test]
    fn lan_addresses() {
        for ip in [
            "192.168.1.20",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.254",
            "169.254.10.1",
            "::ffff:192.168.0.9",
            "fd12:3456::1",
            "fe80::1%eth0",
            "[fe80::abcd]",
        ] {
            assert!(is_lan_ip_str(ip), "{} should be LAN", ip);
        }
        for ip in [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "::1",
            "0.0.0.0",
            "::",
            "2001:db8::1",
            "::ffff:8.8.8.8",
            "",
            "garbage",
        ] {
            assert!(!is_lan_ip_str(ip), "{} should not be LAN", ip);
        }
    }

    #[test]
    fn station_keys_round_trip_and_drop_bad_entries() {
        let pk = [7u8; 32];
        let hex = identity_key_hex(&pk).unwrap();
        assert_eq!(identity_key_bytes(&hex), Some(pk));
        assert!(identity_key_hex(&[1u8; 31]).is_none());
        assert!(identity_key_bytes("abcd").is_none());

        let mut m = std::collections::BTreeMap::new();
        m.insert("123".to_owned(), hex.clone());
        assert_eq!(parse_station_keys(&encode_station_keys(&m)), m);
        let messy = format!(r#"{{"123":"{}","":"{}","9":"zz","8":"abcd"}}"#, hex, hex);
        assert_eq!(parse_station_keys(&messy), m);
        assert!(parse_station_keys("").is_empty());
        assert!(parse_station_keys("[1,2]").is_empty());
        assert_eq!(shop_direct_port(), 21120);
    }

    #[test]
    fn peer_list_parsing() {
        assert_eq!(parse_peer_list(""), Vec::<String>::new());
        assert_eq!(parse_peer_list(" 1 ,, 2,3 "), vec!["1", "2", "3"]);
    }
}
