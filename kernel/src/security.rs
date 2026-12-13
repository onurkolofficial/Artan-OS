//! # Artan OS User Accounts & Administrator Privilege Subsystem (`kernel/src/security.rs`)
//!
//! Implements **Phase 10 — Artan User & Administrator Privilege System**:
//! - Multi-user account database persisted in `/Data/System/users.cfg` with salted
//!   iterative FNV-1a password hashing (`hash_password`).
//! - Role separation between [`UserRole::Standard`] and [`UserRole::Admin`].
//! - Runtime session switching (`login`), privilege elevation (`elevate_with_password`),
//!   user home directories (`/Artan/Users/<username>`), and VFS system-area guard (`can_write_system`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::fs;
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Persistent account database stored under `/Data/System`.
pub const USERS_CFG_PATH: &str = "/Data/System/users.cfg";

/// Privilege tier assigned to an Artan OS user account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserRole {
    Standard,
    Admin,
}

impl UserRole {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Admin => "admin",
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Admin => "Administrator",
        }
    }

    pub fn from_str(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("admin") || s.trim().eq_ignore_ascii_case("yonetici") {
            Self::Admin
        } else {
            Self::Standard
        }
    }
}

/// Registered Artan OS local user account.
#[derive(Clone)]
pub struct UserAccount {
    pub username: String,
    pub display_name: String,
    pub role: UserRole,
    pub home_dir: String,
    pub pass_hash: u64,
}

struct SecurityState {
    users: Vec<UserAccount>,
    active_idx: usize,
    elevated: bool,
    boot_bypass: bool,
}

static SECURITY: IrqSpinLock<SecurityState> = IrqSpinLock::new(SecurityState {
    users: Vec::new(),
    active_idx: 0,
    elevated: false,
    boot_bypass: true,
});

/// Lock-free mirror indicating whether the active session has Admin/elevated write clearance.
static HAS_ADMIN_CLEARANCE: AtomicBool = AtomicBool::new(true);

/// Deterministic salted iterative 64-bit password hash (`#![no_std]`, zero external deps).
pub fn hash_password(username: &str, password: &str) -> u64 {
    if password.is_empty() {
        return 0;
    }
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for round in 0u64..128 {
        for &b in b"ARTAN_OS_SALT_v1:" {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        for &b in username.as_bytes() {
            h ^= b.to_ascii_lowercase() as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        h ^= round.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for &b in password.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        h ^= h >> 33;
    }
    if h == 0 { 1 } else { h }
}

fn default_accounts() -> Vec<UserAccount> {
    vec![
        UserAccount {
            username: String::from("artan"),
            display_name: String::from("Artan Admin"),
            role: UserRole::Admin,
            home_dir: String::from("/Artan/Users/artan"),
            pass_hash: hash_password("artan", "artan"),
        },
        UserAccount {
            username: String::from("guest"),
            display_name: String::from("Guest User"),
            role: UserRole::Standard,
            home_dir: String::from("/Artan/Users/guest"),
            pass_hash: 0,
        },
    ]
}

fn save_accounts_locked(users: &[UserAccount]) {
    let mut out = String::new();
    for u in users {
        out.push_str(&format!(
            "{}:{}:{}:{:016x}\n",
            u.username,
            u.display_name,
            u.role.as_str(),
            u.pass_hash
        ));
    }
    let _ = fs::write_file(USERS_CFG_PATH, out.as_bytes());
}

fn refresh_clearance(st: &SecurityState) {
    let ok = st.boot_bypass
        || st.elevated
        || st
            .users
            .get(st.active_idx)
            .map(|u| u.role == UserRole::Admin)
            .unwrap_or(true);
    HAS_ADMIN_CLEARANCE.store(ok, Ordering::Relaxed);
}

/// Initializes the Artan OS user database from `/Data/System/users.cfg` and ensures user home directories.
pub fn init() {
    let mut loaded = Vec::new();
    if let Ok(bytes) = fs::read_file(USERS_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for line in txt.lines() {
                let parts: Vec<&str> = line.trim().split(':').collect();
                if parts.len() == 4 && !parts[0].is_empty() {
                    if let Ok(hash) = u64::from_str_radix(parts[3], 16) {
                        let uname = String::from(parts[0]);
                        let home = format!("/Artan/Users/{}", uname);
                        loaded.push(UserAccount {
                            username: uname,
                            display_name: String::from(parts[1]),
                            role: UserRole::from_str(parts[2]),
                            home_dir: home,
                            pass_hash: hash,
                        });
                    }
                }
            }
        }
    }

    let need_save = loaded.is_empty();
    if loaded.is_empty() {
        loaded = default_accounts();
    }

    // Ensure every user's home directory exists under `/Artan/Users/<username>`.
    for u in &loaded {
        if !fs::dir_exists(&u.home_dir) {
            let _ = fs::create_dir(&u.home_dir);
        }
    }
    if need_save {
        save_accounts_locked(&loaded);
    }

    let count = loaded.len();
    let active_name = loaded[0].username.clone();
    let active_role = loaded[0].role.as_str();
    {
        let mut st = SECURITY.lock();
        st.users = loaded;
        st.active_idx = 0;
        st.elevated = false;
        st.boot_bypass = false;
        refresh_clearance(&st);
    }
    serial_println!(
        "[SECURITY] Initialized {} user account(s); active='{}' ({}).",
        count,
        active_name,
        active_role
    );
}

/// Lock-free check used by VFS to guard `/Data/System` and `/System/ui/Themes`.
#[inline]
pub fn can_write_system() -> bool {
    HAS_ADMIN_CLEARANCE.load(Ordering::Relaxed)
}

/// Returns a snapshot of the currently logged-in [`UserAccount`].
pub fn active_user() -> UserAccount {
    let st = SECURITY.lock();
    st.users
        .get(st.active_idx)
        .cloned()
        .unwrap_or_else(|| default_accounts().remove(0))
}

/// Returns `true` if the active session currently possesses Admin privileges (native or elevated).
pub fn is_admin_active() -> bool {
    can_write_system()
}

/// Returns a cloned snapshot of all registered user accounts.
pub fn list_users() -> Vec<UserAccount> {
    SECURITY.lock().users.clone()
}

/// Authenticates `username` + `password` and switches the active desktop session if valid.
pub fn login(username: &str, password: &str) -> Result<UserAccount, &'static str> {
    let mut st = SECURITY.lock();
    let Some(idx) = st
        .users
        .iter()
        .position(|u| u.username.eq_ignore_ascii_case(username.trim()))
    else {
        return Err("User not found");
    };
    let expected = st.users[idx].pass_hash;
    let given = hash_password(&st.users[idx].username, password);
    if expected != 0 && expected != given {
        return Err("Incorrect password");
    }
    st.active_idx = idx;
    st.elevated = false;
    refresh_clearance(&st);
    let user = st.users[idx].clone();
    serial_println!(
        "[SECURITY] Logged in as '{}' ({})",
        user.username,
        user.role.as_str()
    );
    Ok(user)
}

/// Temporarily elevates a Standard user session to Administrator by verifying any Admin account password.
pub fn elevate(admin_password: &str) -> Result<(), &'static str> {
    let mut st = SECURITY.lock();
    let valid = st.users.iter().any(|u| {
        u.role == UserRole::Admin
            && (u.pass_hash == 0 || u.pass_hash == hash_password(&u.username, admin_password))
    });
    if !valid {
        return Err("Administrator password verification failed");
    }
    st.elevated = true;
    refresh_clearance(&st);
    serial_println!("[SECURITY] Session elevated to Administrator privileges.");
    Ok(())
}

/// Drops temporary elevation back to the logged-in user's native role.
pub fn drop_elevation() {
    let mut st = SECURITY.lock();
    st.elevated = false;
    refresh_clearance(&st);
}

/// Creates a new local user account (requires Admin clearance) and persists `/Data/System/users.cfg`.
pub fn add_user(
    username: &str,
    display_name: &str,
    role: UserRole,
    password: &str,
) -> Result<(), &'static str> {
    if !can_write_system() {
        return Err("Administrator privileges required (sudo/admin)");
    }
    let clean = username.trim();
    if clean.is_empty() || clean.contains(':') || clean.contains('/') {
        return Err("Invalid username");
    }

    let home = format!("/Artan/Users/{}", clean);
    let mut st = SECURITY.lock();
    if st
        .users
        .iter()
        .any(|u| u.username.eq_ignore_ascii_case(clean))
    {
        return Err("User already exists");
    }

    let acct = UserAccount {
        username: String::from(clean),
        display_name: if display_name.trim().is_empty() {
            String::from(clean)
        } else {
            String::from(display_name.trim())
        },
        role,
        home_dir: home.clone(),
        pass_hash: hash_password(clean, password),
    };
    st.users.push(acct);
    let snapshot = st.users.clone();
    drop(st);

    let _ = fs::create_dir(&home);
    save_accounts_locked(&snapshot);
    serial_println!("[SECURITY] Added user '{}' ({})", clean, role.as_str());
    Ok(())
}

/// Changes password for `username` (self or Admin).
pub fn change_password(username: &str, new_password: &str) -> Result<(), &'static str> {
    let mut st = SECURITY.lock();
    let active_is_admin = st.elevated
        || st
            .users
            .get(st.active_idx)
            .map(|u| u.role == UserRole::Admin)
            .unwrap_or(false);
    let active_name = st
        .users
        .get(st.active_idx)
        .map(|u| u.username.clone())
        .unwrap_or_default();

    let Some(idx) = st
        .users
        .iter()
        .position(|u| u.username.eq_ignore_ascii_case(username.trim()))
    else {
        return Err("User not found");
    };

    if !active_is_admin && !st.users[idx].username.eq_ignore_ascii_case(&active_name) {
        return Err("Administrator privileges required to change another user's password");
    }

    let uname = st.users[idx].username.clone();
    st.users[idx].pass_hash = hash_password(&uname, new_password);
    let snapshot = st.users.clone();
    drop(st);

    // Temporarily ensure system write succeeds if user changed their own password
    let prev = HAS_ADMIN_CLEARANCE.swap(true, Ordering::Relaxed);
    save_accounts_locked(&snapshot);
    HAS_ADMIN_CLEARANCE.store(prev, Ordering::Relaxed);
    Ok(())
}
