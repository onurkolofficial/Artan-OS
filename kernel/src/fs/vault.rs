//! # Artan OS Encrypted AFS Home Vault (`kernel/src/fs/vault.rs`)
//!
//! Implements **Phase 25A — Optional `ChaCha20-Poly1305` Encrypted Home Vault**:
//! - Per-user opt-in encrypted directory at `/Artan/Users/<user>/Vault/*` backed by
//!   RFC 2898 `PBKDF2-HMAC-SHA256` (2048 iterations) key derivation and RFC 8439
//!   `AEAD_CHACHA20_POLY1305` with fresh 96-bit CSPRNG nonces and path-bound AAD.
//! - Transparent VFS integration: when a user initializes their vault, `fs::write_file`
//!   and `fs::read_file` transparently seal/open files under `/Artan/Users/<user>/Vault/*`.
//! - Automatic volatile key zeroization (`lock_vault`) on session lock, sign-out, or user switch.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::crypto::{chacha20, rng, sha256};
use crate::fs;
use crate::serial_println;
use crate::sync::IrqSpinLock;

const META_MAGIC: &[u8; 9] = b"ARTVAULT1";
const BLOB_MAGIC: &[u8; 8] = b"ARTANVLT";
const VERIFY_PLAIN: &[u8; 12] = b"ARTAN_OK_VLT";
const DEFAULT_PBKDF2_ITERS: u32 = 2048;

struct VaultState {
    unlocked_user: Option<String>,
    master_key: [u8; 32],
}

impl VaultState {
    const fn new() -> Self {
        Self {
            unlocked_user: None,
            master_key: [0u8; 32],
        }
    }
}

static VAULT: IrqSpinLock<VaultState> = IrqSpinLock::new(VaultState::new());

/// Zeroizes a secret byte slice using volatile writes so the compiler never elides clearing.
#[inline(never)]
fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe {
            core::ptr::write_volatile(b, 0);
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// RFC 2898 `PBKDF2-HMAC-SHA256` deriving a 256-bit key (`dkLen = 32`, single block `INT(1)`).
pub fn pbkdf2_hmac_sha256(passphrase: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let iters = iterations.max(1);
    let mut salt_blk = Vec::with_capacity(salt.len() + 4);
    salt_blk.extend_from_slice(salt);
    salt_blk.extend_from_slice(&1u32.to_be_bytes());

    let mut u = sha256::hmac_sha256(passphrase, &salt_blk);
    let mut t = u;
    for _ in 1..iters {
        u = sha256::hmac_sha256(passphrase, &u);
        for i in 0..32 {
            t[i] ^= u[i];
        }
    }
    zeroize_bytes(&mut u);
    t
}

/// Extracts the owning username if `rel` (trimmed of leading `/`) points inside
/// `Artan/Users/<user>/Vault/...`.
pub fn vault_owner_for_path(rel: &str) -> Option<&str> {
    let trimmed = rel.trim_matches('/');
    let mut parts = trimmed.split('/');
    let p0 = parts.next()?;
    let p1 = parts.next()?;
    let user = parts.next()?;
    let p3 = parts.next()?;
    let p4 = parts.next(); // must be a file/subdir inside Vault/
    if p0.eq_ignore_ascii_case("Artan")
        && p1.eq_ignore_ascii_case("Users")
        && !user.is_empty()
        && p3.eq_ignore_ascii_case("Vault")
        && p4.is_some()
    {
        Some(user)
    } else {
        None
    }
}

/// Returns `true` if `rel` targets a file inside any user's `/Artan/Users/<user>/Vault/*` directory.
#[allow(dead_code)]
#[inline]
pub fn is_vault_path(rel: &str) -> bool {
    vault_owner_for_path(rel).is_some()
}

/// Returns `true` if `rel` resides inside an initialized encrypted Home Vault.
#[inline]
pub fn is_active_vault_path(rel: &str) -> bool {
    vault_owner_for_path(rel).map(is_initialized).unwrap_or(false)
}

fn meta_path_for(username: &str) -> String {
    format!("/Artan/Users/{}/.vault.meta", username.trim())
}

fn vault_dir_for(username: &str) -> String {
    format!("/Artan/Users/{}/Vault", username.trim())
}

/// Returns `true` if `username` has initialized an encrypted Home Vault (`.vault.meta` exists).
pub fn is_initialized(username: &str) -> bool {
    fs::read_file(&meta_path_for(username))
        .map(|b| b.len() >= 72 && &b[..9] == META_MAGIC)
        .unwrap_or(false)
}

/// Returns `true` if the encrypted Home Vault is currently unlocked for `username`.
pub fn is_unlocked_for(username: &str) -> bool {
    let st = VAULT.lock();
    st.unlocked_user
        .as_deref()
        .map(|u| u.eq_ignore_ascii_case(username))
        .unwrap_or(false)
}

/// Initializes a new encrypted Home Vault for `username` protected by `passphrase`,
/// creates `/Artan/Users/<user>/Vault`, writes `.vault.meta`, and unlocks the vault.
pub fn init_vault(username: &str, passphrase: &str) -> Result<(), &'static str> {
    let clean_user = username.trim();
    if clean_user.is_empty() {
        return Err("Invalid username");
    }
    if passphrase.len() < 4 {
        return Err("Passphrase must be at least 4 characters");
    }
    if is_initialized(clean_user) {
        return Err("Home Vault already initialized — unlock or remove existing vault first");
    }
    let dir = vault_dir_for(clean_user);
    if !fs::dir_exists(&dir) {
        let _ = fs::create_dir(&dir);
    }

    let mut salt = [0u8; 16];
    let mut verify_nonce = [0u8; 12];
    rng::fill_bytes(&mut salt);
    rng::fill_bytes(&mut verify_nonce);

    let key = pbkdf2_hmac_sha256(passphrase.as_bytes(), &salt, DEFAULT_PBKDF2_ITERS);
    let aad = format!("ARTVAULT1:{}", clean_user.to_ascii_lowercase());
    let (verify_ct, verify_tag) =
        chacha20::aead_encrypt(&key, &verify_nonce, aad.as_bytes(), VERIFY_PLAIN);

    let mut meta = Vec::with_capacity(72);
    meta.extend_from_slice(META_MAGIC);
    meta.extend_from_slice(&[0u8; 3]);
    meta.extend_from_slice(&DEFAULT_PBKDF2_ITERS.to_le_bytes());
    meta.extend_from_slice(&salt);
    meta.extend_from_slice(&verify_nonce);
    meta.extend_from_slice(&verify_ct);
    meta.extend_from_slice(&verify_tag);

    let mpath = meta_path_for(clean_user);
    fs::write_file(&mpath, &meta)?;
    let _ = fs::sync();

    {
        let mut st = VAULT.lock();
        zeroize_bytes(&mut st.master_key);
        st.master_key = key;
        st.unlocked_user = Some(String::from(clean_user));
    }
    serial_println!(
        "[VAULT] Initialized & unlocked ChaCha20-Poly1305 Home Vault at {} (PBKDF2-SHA256 {} iters).",
        dir,
        DEFAULT_PBKDF2_ITERS
    );
    Ok(())
}

/// Unlocks an existing encrypted Home Vault for `username` by verifying `passphrase` against `.vault.meta`.
pub fn unlock_vault(username: &str, passphrase: &str) -> Result<(), &'static str> {
    let clean_user = username.trim();
    let meta = fs::read_file(&meta_path_for(clean_user))
        .map_err(|_| "Home Vault is not initialized (run 'vault init <passphrase>')")?;
    if meta.len() < 72 || &meta[..9] != META_MAGIC {
        return Err("Corrupt Home Vault metadata header");
    }
    let iters = u32::from_le_bytes([meta[12], meta[13], meta[14], meta[15]]);
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&meta[16..32]);
    let mut verify_nonce = [0u8; 12];
    verify_nonce.copy_from_slice(&meta[32..44]);
    let verify_ct = &meta[44..56];
    let mut verify_tag = [0u8; 16];
    verify_tag.copy_from_slice(&meta[56..72]);

    let mut key = pbkdf2_hmac_sha256(passphrase.as_bytes(), &salt, iters);
    let aad = format!("ARTVAULT1:{}", clean_user.to_ascii_lowercase());
    let plain = chacha20::aead_decrypt(&key, &verify_nonce, aad.as_bytes(), verify_ct, &verify_tag);
    match plain {
        Some(p) if sha256::ct_eq(&p, VERIFY_PLAIN) => {
            let mut st = VAULT.lock();
            zeroize_bytes(&mut st.master_key);
            st.master_key = key;
            st.unlocked_user = Some(String::from(clean_user));
            zeroize_bytes(&mut key);
            serial_println!("[VAULT] Unlocked Home Vault for '{}'.", clean_user);
            Ok(())
        }
        _ => {
            zeroize_bytes(&mut key);
            Err("Incorrect Home Vault passphrase")
        }
    }
}

/// Immediately locks any unlocked Home Vault and volatile-zeroizes the in-memory master key.
pub fn lock_vault() {
    let prev = {
        let mut st = VAULT.lock();
        zeroize_bytes(&mut st.master_key);
        st.unlocked_user.take()
    };
    if let Some(u) = prev {
        serial_println!("[VAULT] Locked & zeroized Home Vault key for '{}'.", u);
    }
}

fn seal_blob(key: &[u8; 32], rel_path: &str, plaintext: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; 12];
    rng::fill_bytes(&mut nonce);
    let aad = rel_path.trim_matches('/').to_ascii_lowercase();
    let (ct, tag) = chacha20::aead_encrypt(key, &nonce, aad.as_bytes(), plaintext);
    let mut out = Vec::with_capacity(8 + 12 + ct.len() + 16);
    out.extend_from_slice(BLOB_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out.extend_from_slice(&tag);
    out
}

fn open_blob(key: &[u8; 32], rel_path: &str, blob: &[u8]) -> Result<Vec<u8>, &'static str> {
    if blob.len() < 8 + 12 + 16 || &blob[..8] != BLOB_MAGIC {
        return Err("Invalid encrypted vault blob");
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&blob[8..20]);
    let ct_end = blob.len() - 16;
    let ct = &blob[20..ct_end];
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&blob[ct_end..]);
    let aad = rel_path.trim_matches('/').to_ascii_lowercase();
    chacha20::aead_decrypt(key, &nonce, aad.as_bytes(), ct, &tag)
        .ok_or("Vault AEAD authentication failed (wrong key or tampered file)")
}

/// Transparently encrypts `plaintext` when writing to `/Artan/Users/<user>/Vault/*`
/// and `<user>` has an initialized vault.
pub fn maybe_seal_file(rel: &str, plaintext: &[u8]) -> Result<Option<Vec<u8>>, &'static str> {
    let Some(owner) = vault_owner_for_path(rel) else {
        return Ok(None);
    };
    if !is_initialized(owner) {
        return Ok(None);
    }
    let key_opt = {
        let st = VAULT.lock();
        if st
            .unlocked_user
            .as_deref()
            .map(|u| u.eq_ignore_ascii_case(owner))
            .unwrap_or(false)
        {
            Some(st.master_key)
        } else {
            None
        }
    };
    let mut key = key_opt.ok_or("Home Vault is locked — run 'vault unlock <passphrase>' first")?;
    let sealed = seal_blob(&key, rel, plaintext);
    zeroize_bytes(&mut key);
    Ok(Some(sealed))
}

/// Transparently decrypts `raw` when reading an `ARTANVLT` file from `/Artan/Users/<user>/Vault/*`.
pub fn maybe_open_file(rel: &str, raw: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    let Some(owner) = vault_owner_for_path(rel) else {
        return Ok(raw);
    };
    if raw.len() < 8 || &raw[..8] != BLOB_MAGIC {
        return Ok(raw);
    }
    let key_opt = {
        let st = VAULT.lock();
        if st
            .unlocked_user
            .as_deref()
            .map(|u| u.eq_ignore_ascii_case(owner))
            .unwrap_or(false)
        {
            Some(st.master_key)
        } else {
            None
        }
    };
    let mut key = key_opt.ok_or("Home Vault is locked — run 'vault unlock <passphrase>' first")?;
    let res = open_blob(&key, rel, &raw);
    zeroize_bytes(&mut key);
    res
}

/// Returns a human-readable vault status summary for `secinfo` and `vault status`.
pub fn status_summary(username: &str) -> String {
    let init = is_initialized(username);
    if !init {
        return format!("Not initialized (/Artan/Users/{}/Vault)", username);
    }
    if is_unlocked_for(username) {
        format!(
            "UNLOCKED (/Artan/Users/{}/Vault, ChaCha20-Poly1305 + PBKDF2-SHA256)",
            username
        )
    } else {
        format!("LOCKED (/Artan/Users/{}/Vault)", username)
    }
}

/// Boot-time cryptographic self-test verifying PBKDF2-HMAC-SHA256, ChaCha20-Poly1305 seal/open,
/// tamper rejection, path-AAD binding, and volatile key zeroization.
pub fn self_test() -> bool {
    let salt = [0xA5u8; 16];
    let mut key = pbkdf2_hmac_sha256(b"artan-vault-selftest", &salt, 64);
    let path = "Artan/Users/artan/Vault/secret.txt";
    let msg = b"Artan OS Encrypted AFS Home Vault AEAD payload";

    let mut blob = seal_blob(&key, path, msg);
    let roundtrip_ok = open_blob(&key, path, &blob)
        .map(|dec| sha256::ct_eq(&dec, msg))
        .unwrap_or(false);

    // Path-AAD binding check: opening under a different path must fail!
    let aad_reject_ok = open_blob(&key, "Artan/Users/artan/Vault/other.txt", &blob).is_err();

    // Tamper detection check: flipping a single ciphertext bit must fail Poly1305!
    if blob.len() > 24 {
        blob[22] ^= 0x01;
    }
    let tamper_reject_ok = open_blob(&key, path, &blob).is_err();

    zeroize_bytes(&mut key);
    let zero_ok = key.iter().all(|&b| b == 0);

    let ok = roundtrip_ok && aad_reject_ok && tamper_reject_ok && zero_ok;
    serial_println!(
        "[VAULT] Encrypted AFS Home Vault (PBKDF2-SHA256 + ChaCha20-Poly1305) self-test -> ok={}",
        ok
    );
    ok
}
