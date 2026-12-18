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
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::fs;
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Persistent account database stored under `/Data/System`.
pub const USERS_CFG_PATH: &str = crate::constants::PATH.CFG.USERS;

/// Persistent session manager configuration (`last_user`, `require_login`).
pub const SESSION_CFG_PATH: &str = crate::constants::PATH.CFG.SESSION;

/// Active graphical session lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SessionState {
    /// No user session is active (Sign-In screen displayed, all user apps closed).
    SignedOut = 0,
    /// A user session is actively running on the desktop.
    Active = 1,
    /// A user session is running in the background but locked behind the wallpaper Lock Screen.
    Locked = 2,
}

impl SessionState {
    pub const fn as_str(self) -> &'static str {
        let ss = &crate::constants::SYSTEM.SECURITY.SESSION;
        match self {
            Self::SignedOut => ss.SIGNED_OUT,
            Self::Active => ss.ACTIVE,
            Self::Locked => ss.LOCKED,
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::SignedOut,
            2 => Self::Locked,
            _ => Self::Active,
        }
    }
}

/// Privilege tier assigned to an Artan OS user account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserRole {
    Standard,
    Admin,
}

impl UserRole {
    pub const fn as_str(&self) -> &'static str {
        let r = &crate::constants::SYSTEM.SECURITY.ROLE;
        match self {
            Self::Standard => r.STANDARD,
            Self::Admin => r.ADMIN,
        }
    }

    pub const fn label(&self) -> &'static str {
        let r = &crate::constants::SYSTEM.SECURITY.ROLE;
        match self {
            Self::Standard => r.STANDARD_LABEL,
            Self::Admin => r.ADMIN_LABEL,
        }
    }

    pub fn from_str(s: &str) -> Self {
        if crate::constants::matches_any(s, crate::constants::SYSTEM.SECURITY.ROLE.ADMIN_ALIASES) {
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

/// Lock-free mirror of the current [`SessionState`].
static SESSION_STATE: AtomicU8 = AtomicU8::new(SessionState::Active as u8);

/// When `true`, Artan OS opens directly to the full-screen Sign-In screen after boot.
static REQUIRE_LOGIN_ON_BOOT: AtomicBool = AtomicBool::new(false);

/// Executes a kernel-internal VFS write with temporary system clearance and restores prior clearance.
pub fn with_system_write<T>(f: impl FnOnce() -> T) -> T {
    let prev = HAS_ADMIN_CLEARANCE.swap(true, Ordering::AcqRel);
    let res = f();
    HAS_ADMIN_CLEARANCE.store(prev, Ordering::Release);
    res
}

fn save_session_cfg(last_user: &str, require_login: bool) {
    let sk = &crate::constants::SYSTEM.SECURITY.KEY;
    let body = format!(
        "# Artan OS Session Manager Configuration\n{}={}\n{}={}\n",
        sk.LAST_USER, last_user, sk.REQUIRE_LOGIN, require_login
    );
    with_system_write(|| {
        let _ = fs::write_file(SESSION_CFG_PATH, body.as_bytes());
    });
}

fn load_session_cfg() -> (Option<String>, bool) {
    let sk = &crate::constants::SYSTEM.SECURITY.KEY;
    let mut last_user: Option<String> = None;
    let mut req_login = false;
    if let Ok(bytes) = fs::read_file(SESSION_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for line in txt.lines() {
                if let Some((k, v)) = line.trim().split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    if key == sk.LAST_USER && !val.is_empty() {
                        last_user = Some(String::from(val));
                    } else if key == sk.REQUIRE_LOGIN {
                        req_login = crate::constants::parse_bool_flag(val).unwrap_or(false);
                    }
                }
            }
        }
    }
    (last_user, req_login)
}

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

/// Creates `/Artan/Users/<username>` and standard English subdirectories (`Desktop`, `Documents`, `Downloads`, `Pictures`).
fn ensure_user_home_tree(home_dir: &str) {
    let _ = fs::create_dir("/Artan");
    let _ = fs::create_dir(crate::constants::PATH.DIR.USERS_HOME);
    if !fs::dir_exists(home_dir) {
        let _ = fs::create_dir(home_dir);
    }
    for sub in crate::constants::SYSTEM.SECURITY.HOME_SUBDIRS {
        let sub_path = format!("{}/{}", home_dir, sub);
        if !fs::dir_exists(&sub_path) {
            let _ = fs::create_dir(&sub_path);
        }
    }
}

fn default_accounts() -> Vec<UserAccount> {
    let sec = &crate::constants::SYSTEM.SECURITY;
    let users_root = crate::constants::PATH.DIR.USERS_HOME;
    vec![
        UserAccount {
            username: String::from(sec.DEFAULT_ADMIN_USER),
            display_name: String::from(sec.DEFAULT_ADMIN_NAME),
            role: UserRole::Admin,
            home_dir: format!("{}/{}", users_root, sec.DEFAULT_ADMIN_USER),
            pass_hash: hash_password(sec.DEFAULT_ADMIN_USER, sec.DEFAULT_ADMIN_USER),
        },
        UserAccount {
            username: String::from(sec.DEFAULT_GUEST_USER),
            display_name: String::from(sec.DEFAULT_GUEST_NAME),
            role: UserRole::Standard,
            home_dir: format!("{}/{}", users_root, sec.DEFAULT_GUEST_USER),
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

/// Restores the default Artan OS local accounts (`artan` Admin + `guest` Standard),
/// recreates their home folders, and switches the active session back to `artan`.
pub fn reset_to_defaults() {
    let defaults = default_accounts();
    for u in &defaults {
        ensure_user_home_tree(&u.home_dir);
    }
    {
        let mut st = SECURITY.lock();
        st.users = defaults;
        st.active_idx = 0;
        st.elevated = true;
        refresh_clearance(&st);
        save_accounts_locked(&st.users);
    }
    let _ = fs::sync();
    serial_println!("[SECURITY] Restored default accounts (artan=Admin, guest=Standard).");
}

/// Initializes the Artan OS user database from `/Data/System/users.cfg` and ensures user home directories.
pub fn init() {
    let sec = &crate::constants::SYSTEM.SECURITY;
    let users_root = crate::constants::PATH.DIR.USERS_HOME;
    let mut loaded = Vec::new();
    let mut migrated = false;
    if let Ok(bytes) = fs::read_file(USERS_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for line in txt.lines() {
                let parts: Vec<&str> = line.trim().split(':').collect();
                if parts.len() == 4 && !parts[0].is_empty() {
                    if let Ok(hash) = u64::from_str_radix(parts[3], 16) {
                        let mut uname = String::from(parts[0]);
                        let mut dname = String::from(parts[1]);
                        // Auto-migrate legacy Turkish default account names to canonical English.
                        if uname.eq_ignore_ascii_case("artan")
                            && (dname.eq_ignore_ascii_case("Artan Yonetici") || dname == "Artan Yönetici")
                        {
                            dname = String::from(sec.DEFAULT_ADMIN_NAME);
                            migrated = true;
                        } else if uname.eq_ignore_ascii_case("misafir") {
                            uname = String::from(sec.DEFAULT_GUEST_USER);
                            dname = String::from(sec.DEFAULT_GUEST_NAME);
                            migrated = true;
                        } else if dname.eq_ignore_ascii_case("Misafir Kullanici")
                            || dname == "Misafir Kullanıcı"
                        {
                            dname = String::from(sec.DEFAULT_GUEST_NAME);
                            migrated = true;
                        }
                        if loaded.iter().any(|u: &UserAccount| u.username.eq_ignore_ascii_case(&uname)) {
                            migrated = true;
                            continue;
                        }
                        let home = format!("{}/{}", users_root, uname);
                        loaded.push(UserAccount {
                            username: uname,
                            display_name: dname,
                            role: UserRole::from_str(parts[2]),
                            home_dir: home,
                            pass_hash: hash,
                        });
                    }
                }
            }
        }
    }

    let need_save = loaded.is_empty() || migrated;
    if loaded.is_empty() {
        loaded = default_accounts();
    }

    // Ensure every user's home directory & standard English subdirectories exist under `/Artan/Users/<username>`.
    for u in &loaded {
        ensure_user_home_tree(&u.home_dir);
    }
    if need_save {
        save_accounts_locked(&loaded);
        let _ = fs::sync();
    }

    let (saved_last_user, req_login) = load_session_cfg();
    REQUIRE_LOGIN_ON_BOOT.store(req_login, Ordering::Release);

    let initial_idx = saved_last_user
        .as_deref()
        .and_then(|name| loaded.iter().position(|u| u.username.eq_ignore_ascii_case(name)))
        .unwrap_or(0);

    let count = loaded.len();
    let active_name = loaded[initial_idx].username.clone();
    let active_home = loaded[initial_idx].home_dir.clone();
    let active_role = loaded[initial_idx].role.as_str();
    {
        let mut st = SECURITY.lock();
        st.users = loaded;
        st.active_idx = initial_idx;
        st.elevated = false;
        st.boot_bypass = false;
        refresh_clearance(&st);
    }
    SESSION_STATE.store(
        if req_login {
            SessionState::SignedOut as u8
        } else {
            SessionState::Active as u8
        },
        Ordering::Release,
    );
    crate::shell::set_current_dir(&active_home);
    serial_println!(
        "[SECURITY] Initialized {} user account(s); active='{}' ({}, require_login={}).",
        count,
        active_name,
        active_role,
        req_login
    );
}

/// Returns the current [`SessionState`] (`SignedOut`, `Active`, or `Locked`).
#[inline]
pub fn session_state() -> SessionState {
    SessionState::from_u8(SESSION_STATE.load(Ordering::Acquire))
}

/// Marks the active session as locked (`true`) or unlocked (`false`).
pub fn set_locked(locked: bool) {
    let next = if locked {
        SessionState::Locked
    } else {
        SessionState::Active
    };
    SESSION_STATE.store(next as u8, Ordering::Release);
}

/// Signs out the current user session, dropping any temporary elevation and clearing active session state.
pub fn sign_out() {
    let prev_name = {
        let mut st = SECURITY.lock();
        st.elevated = false;
        refresh_clearance(&st);
        st.users
            .get(st.active_idx)
            .map(|u| u.username.clone())
            .unwrap_or_default()
    };
    SESSION_STATE.store(SessionState::SignedOut as u8, Ordering::Release);
    serial_println!("[SECURITY] Signed out session for '{}'.", prev_name);
}

/// Returns `true` if Artan OS should open directly to the Sign-In screen after boot.
#[inline]
pub fn require_login_on_boot() -> bool {
    REQUIRE_LOGIN_ON_BOOT.load(Ordering::Acquire)
}

/// Enables or disables requiring user sign-in on system boot (`/Data/System/session.cfg`).
pub fn set_require_login_on_boot(enabled: bool) -> Result<(), &'static str> {
    if !can_write_system() {
        return Err("Administrator privileges required");
    }
    REQUIRE_LOGIN_ON_BOOT.store(enabled, Ordering::Release);
    let cur = active_user();
    save_session_cfg(&cur.username, enabled);
    serial_println!("[SECURITY] Boot sign-in screen require_login={}.", enabled);
    Ok(())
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
    drop(st);

    if !fs::dir_exists(&user.home_dir) {
        let _ = fs::create_dir(&user.home_dir);
    }
    SESSION_STATE.store(SessionState::Active as u8, Ordering::Release);
    save_session_cfg(&user.username, require_login_on_boot());
    crate::shell::set_current_dir(&user.home_dir);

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

    ensure_user_home_tree(&home);
    save_accounts_locked(&snapshot);
    serial_println!("[SECURITY] Added user '{}' ({})", clean, role.as_str());
    Ok(())
}

/// Removes an existing local user account (requires Admin clearance; cannot remove active user or last Admin).
pub fn remove_user(username: &str) -> Result<(), &'static str> {
    if !can_write_system() {
        return Err("Administrator privileges required (sudo/admin)");
    }
    let clean = username.trim();
    let mut st = SECURITY.lock();
    let Some(idx) = st
        .users
        .iter()
        .position(|u| u.username.eq_ignore_ascii_case(clean))
    else {
        return Err("User not found");
    };
    if idx == st.active_idx {
        return Err("Cannot remove currently signed-in user");
    }
    if st.users[idx].role == UserRole::Admin {
        let admin_count = st
            .users
            .iter()
            .filter(|u| u.role == UserRole::Admin)
            .count();
        if admin_count <= 1 {
            return Err("Cannot remove the last Administrator account");
        }
    }
    let removed = st.users.remove(idx);
    if st.active_idx > idx {
        st.active_idx -= 1;
    }
    let snapshot = st.users.clone();
    drop(st);

    save_accounts_locked(&snapshot);
    serial_println!("[SECURITY] Removed user '{}'.", removed.username);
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
