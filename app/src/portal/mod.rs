//! Optional Firestore portal: two owner-only pages (Add sale, Warranty log) that read and write
//! a Firestore project over REST. Generic on purpose: the project id, web API key and OAuth
//! client are typed in Settings, nothing project-specific is compiled in.
//!
//! - `auth`: Google sign-in through the browser (loopback + PKCE), exchanged for a Firebase
//!   session; the refresh token lives in Windows Credential Manager.
//! - `fs`: the Firestore REST calls and the value codec.
//! - `cache`: `portal_cache.db`, a SQLite copy of the two collections (never `tracker.db`).
//! - `worker`: the portal thread: delta sync through `audit_log`, writes, the offline queue.

pub mod auth;
pub mod cache;
pub mod demo;
pub mod fs;
pub mod model;
pub mod worker;

pub use model::{PortalModel, PriceItem, Product, Sale};
pub use worker::{spawn, Handle, PCmd, PMsg, PWrite, WriteErr, WriteOk};

/// Collections the portal pages use. Names match the web portal.
pub const SALES: &str = "sales";
pub const PRODUCTS: &str = "product_tracker";
pub const AUDIT: &str = "audit_log";
pub const SHOPS: &str = "shops";
pub const PRICES: &str = "price_list";

/// Cryptographically random bytes from the OS.
pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
        // SAFETY: `buf` is a live, writable buffer of `n` bytes.
        unsafe { BCryptGenRandom(std::ptr::null_mut(), buf.as_mut_ptr(), n as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    }
    #[cfg(not(windows))]
    {
        use std::hash::{BuildHasher, Hasher};
        for chunk in buf.chunks_mut(8) {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
            let v = h.finish().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
    buf
}

/// A 20-character document id, the same alphabet and length Firestore's SDKs use.
pub fn auto_id() -> String {
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    random_bytes(20).iter().map(|b| ALPHA[(*b as usize) % ALPHA.len()] as char).collect()
}

/// base64url without padding (PKCE).
pub fn b64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 2);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if c.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char);
        }
        if c.len() > 2 {
            out.push(T[n as usize & 63] as char);
        }
    }
    out
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The shop's local time (the web portal works in Asia/Dhaka, UTC+6, no DST).
pub fn shop_now() -> chrono::NaiveDateTime {
    chrono::Utc::now().naive_utc() + chrono::Duration::hours(6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b64url_matches_rfc4648() {
        assert_eq!(b64url(b""), "");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn auto_ids_look_like_firestore_ids() {
        let a = auto_id();
        assert_eq!(a.len(), 20);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(a, auto_id());
    }
}
