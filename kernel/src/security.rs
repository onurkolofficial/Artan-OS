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
    pub pass_hash: String,
}

impl UserAccount {
    /// Returns `true` if this account requires a non-empty password.
    #[inline]
    pub fn has_password(&self) -> bool {
        !self.pass_hash.is_empty() && self.pass_hash != "0"
    }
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

/// System-wide verification mode used by all Administrator & Permission dialogs (UAC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AdminAuthMode {
    /// Require entering an Administrator password.
    Password = 0,
    /// Show a Security confirmation dialog (`Cancel` / `Allow`) without requiring a password.
    Confirm = 1,
}

impl AdminAuthMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Confirm => "confirm",
        }
    }

    pub fn from_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("password")
            || t.eq_ignore_ascii_case("pass")
            || t.eq_ignore_ascii_case("pw")
            || t == "0"
        {
            Self::Password
        } else {
            Self::Confirm
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Confirm,
            _ => Self::Password,
        }
    }
}

/// Lock-free mirror indicating whether the active session has Admin/elevated write clearance.
static HAS_ADMIN_CLEARANCE: AtomicBool = AtomicBool::new(true);

/// Lock-free mirror of the current [`SessionState`].
static SESSION_STATE: AtomicU8 = AtomicU8::new(SessionState::Active as u8);

/// When `true`, Artan OS opens directly to the full-screen Sign-In screen after boot.
static REQUIRE_LOGIN_ON_BOOT: AtomicBool = AtomicBool::new(false);

/// System-wide Administrator permission prompt mode (`Confirm` by default, or `Password`).
static ADMIN_AUTH_MODE: AtomicU8 = AtomicU8::new(AdminAuthMode::Confirm as u8);

struct SystemWriteGuard;

impl Drop for SystemWriteGuard {
    fn drop(&mut self) {
        crate::task::exit_system_write();
    }
}

/// Executes a kernel-internal VFS write with temporary per-task system clearance
/// (stored on the executing task's TCB so preemption and SMP core migration cannot leak privilege).
pub fn with_system_write<T>(f: impl FnOnce() -> T) -> T {
    crate::task::enter_system_write();
    let _guard = SystemWriteGuard;
    f()
}

fn save_session_cfg(last_user: &str, require_login: bool, uac_mode: AdminAuthMode) {
    let sk = &crate::constants::SYSTEM.SECURITY.KEY;
    let body = format!(
        "# Artan OS Session Manager Configuration\n{}={}\n{}={}\n{}={}\n",
        sk.LAST_USER,
        last_user,
        sk.REQUIRE_LOGIN,
        require_login,
        sk.UAC_MODE,
        uac_mode.as_str()
    );
    with_system_write(|| {
        let _ = fs::write_file(SESSION_CFG_PATH, body.as_bytes());
    });
}

fn load_session_cfg() -> (Option<String>, bool, AdminAuthMode) {
    let sk = &crate::constants::SYSTEM.SECURITY.KEY;
    let mut last_user: Option<String> = None;
    let mut req_login = false;
    let mut uac_mode = AdminAuthMode::Confirm;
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
                    } else if key == sk.UAC_MODE {
                        uac_mode = AdminAuthMode::from_str(val);
                    }
                }
            }
        }
    }
    (last_user, req_login, uac_mode)
}

/// Iteration count for per-user salted `PBKDF2-HMAC-SHA256` password hashing.
const USER_PBKDF2_ITERS: u32 = 4096;

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn hex_to_bytes<const N: usize>(s: &str) -> Option<[u8; N]> {
    let b = s.as_bytes();
    if b.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for i in 0..N {
        let hi = match b[i * 2] {
            b'0'..=b'9' => b[i * 2] - b'0',
            b'a'..=b'f' => b[i * 2] - b'a' + 10,
            b'A'..=b'F' => b[i * 2] - b'A' + 10,
            _ => return None,
        };
        let lo = match b[i * 2 + 1] {
            b'0'..=b'9' => b[i * 2 + 1] - b'0',
            b'a'..=b'f' => b[i * 2 + 1] - b'a' + 10,
            b'A'..=b'F' => b[i * 2 + 1] - b'A' + 10,
            _ => return None,
        };
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

/// Legacy FNV-1a password hash preserved solely for transparent read & auto-upgrade of old `users.cfg`.
fn legacy_fnv_hash(username: &str, password: &str) -> u64 {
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

/// Per-user salted `PBKDF2-HMAC-SHA256` password hash (`pbkdf2$<32hex_salt>$<64hex_dk>`).
pub fn hash_password(_username: &str, password: &str) -> String {
    if password.is_empty() {
        return String::new();
    }
    let mut salt = [0u8; 16];
    crate::crypto::rng::fill_bytes(&mut salt);
    let dk = crate::fs::vault::pbkdf2_hmac_sha256(password.as_bytes(), &salt, USER_PBKDF2_ITERS);
    format!("pbkdf2${}${}", bytes_to_hex(&salt), bytes_to_hex(&dk))
}

/// Verifies `password` against `stored` in constant time.
/// Returns `(matched, needs_legacy_upgrade)`.
fn verify_password_hash(username: &str, stored: &str, password: &str) -> (bool, bool) {
    if stored.is_empty() || stored == "0" {
        return (true, false);
    }
    if let Some(rest) = stored.strip_prefix("pbkdf2$") {
        let Some((salt_hex, dk_hex)) = rest.split_once('$') else {
            return (false, false);
        };
        let (Some(salt), Some(expected)) = (hex_to_bytes::<16>(salt_hex), hex_to_bytes::<32>(dk_hex))
        else {
            return (false, false);
        };
        let dk = crate::fs::vault::pbkdf2_hmac_sha256(password.as_bytes(), &salt, USER_PBKDF2_ITERS);
        return (crate::crypto::sha256::ct_eq(&dk, &expected), false);
    }
    if let Ok(legacy_expected) = u64::from_str_radix(stored, 16) {
        if legacy_expected == 0 {
            return (true, false);
        }
        let given = legacy_fnv_hash(username, password);
        let ok = crate::crypto::sha256::ct_eq(
            &legacy_expected.to_le_bytes(),
            &given.to_le_bytes(),
        );
        return (ok, ok);
    }
    (false, false)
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
            pass_hash: String::new(),
        },
    ]
}

fn save_accounts_locked(users: &[UserAccount]) {
    let mut out = String::new();
    for u in users {
        let h = if u.has_password() {
            u.pass_hash.as_str()
        } else {
            "0"
        };
        out.push_str(&format!(
            "{}:{}:{}:{}\n",
            u.username,
            u.display_name,
            u.role.as_str(),
            h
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
                    let raw_hash = parts[3].trim();
                    let valid_hash = raw_hash == "0"
                        || raw_hash.is_empty()
                        || raw_hash.starts_with("pbkdf2$")
                        || u64::from_str_radix(raw_hash, 16).is_ok();
                    if valid_hash {
                        let hash = if raw_hash == "0"
                            || u64::from_str_radix(raw_hash, 16).ok() == Some(0)
                        {
                            String::new()
                        } else {
                            String::from(raw_hash)
                        };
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

    let (saved_last_user, req_login, uac_mode) = load_session_cfg();
    REQUIRE_LOGIN_ON_BOOT.store(req_login, Ordering::Release);
    ADMIN_AUTH_MODE.store(uac_mode as u8, Ordering::Release);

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
    init_permissions();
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
    if locked {
        crate::fs::vault::lock_vault();
    }
    let next = if locked {
        SessionState::Locked
    } else {
        SessionState::Active
    };
    SESSION_STATE.store(next as u8, Ordering::Release);
}

/// Signs out the current user session, dropping any temporary elevation and clearing active session state.
pub fn sign_out() {
    crate::fs::vault::lock_vault();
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
    save_session_cfg(&cur.username, enabled, admin_auth_mode());
    serial_println!("[SECURITY] Boot sign-in screen require_login={}.", enabled);
    Ok(())
}

/// Returns the active system-wide Administrator permission prompt mode (`Password` or `Confirm`).
#[inline]
pub fn admin_auth_mode() -> AdminAuthMode {
    AdminAuthMode::from_u8(ADMIN_AUTH_MODE.load(Ordering::Acquire))
}

/// Updates and persists the system-wide Administrator permission prompt mode (`Password` or `Confirm`).
pub fn set_admin_auth_mode(mode: AdminAuthMode) -> Result<(), &'static str> {
    if !can_write_system() {
        return Err("Administrator privileges required");
    }
    ADMIN_AUTH_MODE.store(mode as u8, Ordering::Release);
    let cur = active_user();
    save_session_cfg(&cur.username, require_login_on_boot(), mode);
    serial_println!("[SECURITY] Administrator permission mode set to '{}'.", mode.as_str());
    Ok(())
}

/// Lock-free fast-path check used by VFS to guard `/Data/System` and `/System/ui/Themes`.
#[inline]
pub fn can_write_system() -> bool {
    HAS_ADMIN_CLEARANCE.load(Ordering::Acquire) || crate::task::current_task_has_system_write()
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
    let (matched, upgrade) =
        verify_password_hash(&st.users[idx].username, &st.users[idx].pass_hash, password);
    if !matched {
        return Err("Incorrect password");
    }
    let upgraded_snapshot = if upgrade {
        let uname = st.users[idx].username.clone();
        st.users[idx].pass_hash = hash_password(&uname, password);
        Some(st.users.clone())
    } else {
        None
    };
    st.active_idx = idx;
    st.elevated = false;
    refresh_clearance(&st);
    let user = st.users[idx].clone();
    drop(st);

    if let Some(snap) = upgraded_snapshot {
        with_system_write(|| save_accounts_locked(&snap));
    }

    if !fs::dir_exists(&user.home_dir) {
        let _ = fs::create_dir(&user.home_dir);
    }
    crate::fs::vault::lock_vault();
    SESSION_STATE.store(SessionState::Active as u8, Ordering::Release);
    save_session_cfg(&user.username, require_login_on_boot(), admin_auth_mode());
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
    let mut matched_idx = None;
    let mut needs_upgrade = false;
    for (idx, u) in st.users.iter().enumerate() {
        if u.role == UserRole::Admin {
            let (ok, upg) = verify_password_hash(&u.username, &u.pass_hash, admin_password);
            if ok {
                matched_idx = Some(idx);
                needs_upgrade = upg;
                break;
            }
        }
    }
    let Some(idx) = matched_idx else {
        return Err("Administrator password verification failed");
    };
    let upgraded_snap = if needs_upgrade {
        let uname = st.users[idx].username.clone();
        st.users[idx].pass_hash = hash_password(&uname, admin_password);
        Some(st.users.clone())
    } else {
        None
    };
    st.elevated = true;
    refresh_clearance(&st);
    drop(st);

    if let Some(snap) = upgraded_snap {
        with_system_write(|| save_accounts_locked(&snap));
    }
    serial_println!("[SECURITY] Session elevated to Administrator privileges.");
    Ok(())
}

/// Elevates the current session via user confirmation when [`AdminAuthMode::Confirm`] is active.
pub fn elevate_confirmed() -> Result<(), &'static str> {
    if admin_auth_mode() != AdminAuthMode::Confirm {
        return Err("Administrator password verification is required");
    }
    let mut st = SECURITY.lock();
    st.elevated = true;
    refresh_clearance(&st);
    serial_println!("[SECURITY] Session elevated to Administrator privileges (confirm-only mode).");
    Ok(())
}

/// Drops temporary elevation back to the logged-in user's native role.
pub fn drop_elevation() {
    let mut st = SECURITY.lock();
    st.elevated = false;
    refresh_clearance(&st);
}

/// Updates an existing account's [`UserRole`] (`Admin` or `Standard`), guarding against demoting
/// the last Administrator account.
pub fn set_user_role(username: &str, new_role: UserRole) -> Result<(), &'static str> {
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
    if st.users[idx].role == UserRole::Admin && new_role != UserRole::Admin {
        let admin_count = st
            .users
            .iter()
            .filter(|u| u.role == UserRole::Admin)
            .count();
        if admin_count <= 1 {
            return Err("Cannot demote the last Administrator account");
        }
    }
    let uname = st.users[idx].username.clone();
    st.users[idx].role = new_role;
    refresh_clearance(&st);
    let snapshot = st.users.clone();
    drop(st);

    save_accounts_locked(&snapshot);
    serial_println!("[SECURITY] Updated role for '{}' -> '{}'.", uname, new_role.as_str());
    Ok(())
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
    with_system_write(|| save_accounts_locked(&snapshot));
    Ok(())
}

// ============================================================================
// Phase 20A/20B: POSIX UID/GID Mapping & Ring 3 Application Capabilities
// ============================================================================

/// Returns deterministic numeric `(uid, gid)` for the currently signed-in Artan OS user.
pub fn current_uid_gid() -> (u32, u32) {
    let st = SECURITY.lock();
    if let Some(u) = st.users.get(st.active_idx) {
        uid_gid_for_account(st.active_idx, u)
    } else {
        (0, 0)
    }
}

/// Resolves a username or numeric UID string into `(uid, gid)` for `chown`.
pub fn lookup_uid_gid(spec: &str) -> Option<(u32, u32)> {
    let s = spec.trim();
    if let Ok(num) = s.parse::<u32>() {
        return Some((num, num));
    }
    if s.eq_ignore_ascii_case("root") {
        return Some((0, 0));
    }
    let st = SECURITY.lock();
    for (idx, u) in st.users.iter().enumerate() {
        if u.username.eq_ignore_ascii_case(s) {
            return Some(uid_gid_for_account(idx, u));
        }
    }
    None
}

/// Maps a numeric UID back to a readable username for `stat` output.
pub fn uid_to_name(uid: u32) -> String {
    if uid == 0 {
        return String::from("root");
    }
    let st = SECURITY.lock();
    for (idx, u) in st.users.iter().enumerate() {
        let (u_id, _) = uid_gid_for_account(idx, u);
        if u_id == uid {
            return u.username.clone();
        }
    }
    format!("{}", uid)
}

fn uid_gid_for_account(idx: usize, u: &UserAccount) -> (u32, u32) {
    if u.role == UserRole::Admin && u.username.eq_ignore_ascii_case("artan") {
        (1000, 1000)
    } else if u.username.eq_ignore_ascii_case("guest") {
        (1001, 1001)
    } else {
        let id = 1000 + (idx as u32);
        (id, id)
    }
}

/// Phase 20B Ring 3 Application Capability Bitflags parsed from `.artapp` manifests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppCapabilities(pub u32);

#[allow(dead_code)]
impl AppCapabilities {
    pub const NONE: u32 = 0;
    pub const STORAGE_APPDATA: u32 = 1 << 0;
    pub const STORAGE_READ: u32 = 1 << 1;
    pub const STORAGE_WRITE: u32 = 1 << 2;
    pub const STORAGE_APPS: u32 = 1 << 3;
    pub const NETWORK: u32 = 1 << 4;
    pub const AUDIO: u32 = 1 << 5;
    pub const VIDEO_CAPTURE: u32 = 1 << 6;
    pub const HARDWARE: u32 = 1 << 7;
    pub const SYSTEM_CONFIG: u32 = 1 << 8;
    pub const PROCESS_CTRL: u32 = 1 << 9;
    pub const SHELL_EXEC: u32 = 1 << 10;
    pub const DESKTOP: u32 = 1 << 11;
    pub const TELEMETRY: u32 = 1 << 12;
    pub const DRIVER_HW: u32 = 1 << 13;
    pub const SYSTEM_SHELL: u32 = 1 << 14;
    pub const CAMERA: u32 = 1 << 15;

    /// Full unrestricted capability set (Ring 0 kernel tasks and legacy raw ELF binaries).
    pub const ALL: Self = Self(0xFFFF_FFFF);

    /// Default minimal sandbox capabilities granted to every `.artapp` (`/Data/Apps/{id}` & `/Data/Temp`).
    pub const SANDBOX_DEFAULT: Self = Self(Self::STORAGE_APPDATA);

    #[inline]
    pub const fn has(self, flag: u32) -> bool {
        (self.0 & flag) == flag
    }

    /// Parses comma-separated `permissions=...` from an `.artapp` manifest into capability bitflags.
    pub fn from_manifest_permissions(raw: &str) -> Self {
        let mut bits = Self::STORAGE_APPDATA; // Every app owns its `/Data/Apps/{id}` & `/Data/Logs/{id}` sandbox
        for tok in raw.split(',') {
            let t = tok.trim();
            if t.is_empty() || t.eq_ignore_ascii_case("none") {
                continue;
            }
            if t.eq_ignore_ascii_case("all") {
                return Self::ALL;
            } else if t.eq_ignore_ascii_case("storage.read") || t.eq_ignore_ascii_case("fs.read") {
                bits |= Self::STORAGE_READ;
            } else if t.eq_ignore_ascii_case("storage.write") || t.eq_ignore_ascii_case("fs.write") {
                bits |= Self::STORAGE_READ | Self::STORAGE_WRITE;
            } else if t.eq_ignore_ascii_case("storage.appdata") || t.eq_ignore_ascii_case("storage.temp") {
                bits |= Self::STORAGE_APPDATA;
            } else if t.eq_ignore_ascii_case("storage.apps") {
                bits |= Self::STORAGE_READ | Self::STORAGE_APPS;
            } else if t.eq_ignore_ascii_case("network") {
                bits |= Self::NETWORK;
            } else if t.eq_ignore_ascii_case("audio") {
                bits |= Self::AUDIO;
            } else if t.eq_ignore_ascii_case("capture") || t.eq_ignore_ascii_case("video") {
                bits |= Self::VIDEO_CAPTURE;
            } else if t.eq_ignore_ascii_case("camera") {
                bits |= Self::CAMERA | Self::VIDEO_CAPTURE;
            } else if t.eq_ignore_ascii_case("hardware.read") || t.eq_ignore_ascii_case("hardware.control") {
                bits |= Self::HARDWARE;
            } else if t.eq_ignore_ascii_case("system.config") {
                bits |= Self::SYSTEM_CONFIG | Self::HARDWARE | Self::AUDIO | Self::CAMERA | Self::STORAGE_READ;
            } else if t.eq_ignore_ascii_case("process.spawn") || t.eq_ignore_ascii_case("process.kill") {
                bits |= Self::PROCESS_CTRL;
            } else if t.eq_ignore_ascii_case("shell.exec") || t.eq_ignore_ascii_case("console.read") {
                bits |= Self::SHELL_EXEC | Self::STORAGE_READ | Self::STORAGE_WRITE | Self::NETWORK;
            } else if t.eq_ignore_ascii_case("desktop.shortcuts") {
                bits |= Self::DESKTOP;
            } else if t.eq_ignore_ascii_case("system.shell") {
                bits |= Self::SYSTEM_SHELL | Self::DESKTOP | Self::STORAGE_READ | Self::STORAGE_WRITE | Self::PROCESS_CTRL;
            } else if t.eq_ignore_ascii_case("system.telemetry") || t.eq_ignore_ascii_case("diagnostic") {
                bits |= Self::TELEMETRY;
            }
        }
        Self(bits)
    }

    /// Formats active capability bitflags into a concise comma-separated list for `caps` / `secinfo`.
    pub fn describe(self) -> String {
        if self.0 == 0xFFFF_FFFF {
            return String::from("ALL (Unrestricted)");
        }
        let table: &[(u32, &str)] = &[
            (Self::STORAGE_APPDATA, "appdata"),
            (Self::STORAGE_READ, "fs.read"),
            (Self::STORAGE_WRITE, "fs.write"),
            (Self::STORAGE_APPS, "fs.apps"),
            (Self::NETWORK, "net"),
            (Self::AUDIO, "audio"),
            (Self::VIDEO_CAPTURE, "capture"),
            (Self::HARDWARE, "hw"),
            (Self::SYSTEM_CONFIG, "sys.cfg"),
            (Self::PROCESS_CTRL, "proc"),
            (Self::SHELL_EXEC, "shell"),
            (Self::DESKTOP, "desktop"),
            (Self::TELEMETRY, "telemetry"),
            (Self::DRIVER_HW, "driver.hw"),
            (Self::SYSTEM_SHELL, "sys.shell"),
            (Self::CAMERA, "camera"),
        ];
        let mut out = String::new();
        for &(bit, name) in table {
            if (self.0 & bit) != 0 {
                if !out.is_empty() {
                    out.push(',');
                }
                out.push_str(name);
            }
        }
        if out.is_empty() {
            String::from("none")
        } else {
            out
        }
    }
}

/// Checks whether a Ring 3 app with `app_id` and `caps` is allowed to read/list/stat `vfs_path`.
pub fn check_app_read_access(app_id: &str, caps: AppCapabilities, vfs_path: &str) -> bool {
    if caps.has(AppCapabilities::STORAGE_READ) {
        return true;
    }
    let norm = crate::fs::normalize_rel_path(vfs_path);
    let rel = norm.as_str();
    let in_dir = |base: &str| {
        rel.eq_ignore_ascii_case(base)
            || (rel.len() > base.len()
                && rel[..base.len()].eq_ignore_ascii_case(base)
                && rel.as_bytes()[base.len()] == b'/')
    };
    // Shared read-only system UI assets, fonts, locales, scripts, and ephemeral temp
    if rel.eq_ignore_ascii_case("System")
        || in_dir("System/ui")
        || in_dir("System/Fonts")
        || in_dir("System/Languages")
        || in_dir("System/Scripts")
        || in_dir("Data/Temp")
    {
        return true;
    }
    // Always allow app's own `/Data/Apps/{app_id}/*` and `/Data/Logs/{app_id}/*` sandbox!
    if !app_id.is_empty() {
        let app_dir = format!("Data/Apps/{}", app_id);
        let log_dir = format!("Data/Logs/{}", app_id);
        if in_dir(&app_dir)
            || in_dir(&log_dir)
            || rel.eq_ignore_ascii_case("Data/Apps")
            || rel.eq_ignore_ascii_case("Data/Logs")
        {
            return true;
        }
    }
    // Allow `/Artan/Apps/*` when `CAP_STORAGE_APPS` is granted
    if caps.has(AppCapabilities::STORAGE_APPS) && in_dir("Artan/Apps") {
        return true;
    }
    // Allow active user's Desktop directory (`/Artan/Users/<user>/Desktop`) when `CAP_DESKTOP` is granted
    if caps.has(AppCapabilities::DESKTOP) {
        let user = active_user();
        let desk_dir = format!("Artan/Users/{}/Desktop", user.username);
        if in_dir(&desk_dir) {
            return true;
        }
    }
    false
}

/// Checks whether a Ring 3 app with `app_id` and `caps` is allowed to write/modify `vfs_path`.
pub fn check_app_write_access(app_id: &str, caps: AppCapabilities, vfs_path: &str) -> bool {
    if caps.has(AppCapabilities::STORAGE_WRITE) {
        return true;
    }
    let norm = crate::fs::normalize_rel_path(vfs_path);
    let rel = norm.as_str();
    let in_dir = |base: &str| {
        rel.eq_ignore_ascii_case(base)
            || (rel.len() > base.len()
                && rel[..base.len()].eq_ignore_ascii_case(base)
                && rel.as_bytes()[base.len()] == b'/')
    };
    // Always allow `/Data/Temp/*`
    if in_dir("Data/Temp") {
        return true;
    }
    // Always allow app's own `/Data/Apps/{app_id}/*` and `/Data/Logs/{app_id}/*` sandbox!
    if !app_id.is_empty() {
        let app_dir = format!("Data/Apps/{}", app_id);
        let log_dir = format!("Data/Logs/{}", app_id);
        if in_dir(&app_dir)
            || in_dir(&log_dir)
            || rel.eq_ignore_ascii_case("Data/Apps")
            || rel.eq_ignore_ascii_case("Data/Logs")
        {
            return true;
        }
    }
    // Allow `/Artan/Apps/*` when `CAP_STORAGE_APPS` is granted (e.g. Artan Installer)
    if caps.has(AppCapabilities::STORAGE_APPS) && in_dir("Artan/Apps") {
        return true;
    }
    // Allow active user's Desktop directory (`/Artan/Users/<user>/Desktop`) when `CAP_DESKTOP` is granted
    if caps.has(AppCapabilities::DESKTOP) {
        let user = active_user();
        let desk_dir = format!("Artan/Users/{}/Desktop", user.username);
        if in_dir(&desk_dir) {
            return true;
        }
    }
    false
}

// ============================================================================
// Phase 25A: Interactive Runtime Permission Prompts & Persistent Policy Store
// ============================================================================

/// Persistent runtime capability override policy (`/Data/System/permissions.cfg`).
pub const PERMISSIONS_CFG_PATH: &str = "/Data/System/permissions.cfg";

/// Persisted user decision for an application capability override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermDecision {
    Undecided,
    Allowed,
    Denied,
}

#[derive(Clone)]
struct RuntimePermEntry {
    app_id: String,
    cap_name: String,
    cap_flag: u32,
    allow: bool,
}

static RUNTIME_PERMS: IrqSpinLock<Vec<RuntimePermEntry>> = IrqSpinLock::new(Vec::new());
static PENDING_PERM_PROMPTS: IrqSpinLock<Vec<(String, String)>> = IrqSpinLock::new(Vec::new());

/// Maps a single capability bitflag to its canonical short permission identifier.
pub const fn cap_name_from_flag(flag: u32) -> &'static str {
    match flag {
        AppCapabilities::STORAGE_APPDATA => "appdata",
        AppCapabilities::STORAGE_READ => "fs.read",
        AppCapabilities::STORAGE_WRITE => "fs.write",
        AppCapabilities::STORAGE_APPS => "fs.apps",
        AppCapabilities::NETWORK => "net",
        AppCapabilities::AUDIO => "audio",
        AppCapabilities::VIDEO_CAPTURE => "capture",
        AppCapabilities::HARDWARE => "hw",
        AppCapabilities::SYSTEM_CONFIG => "sys.cfg",
        AppCapabilities::PROCESS_CTRL => "proc",
        AppCapabilities::SHELL_EXEC => "shell",
        AppCapabilities::DESKTOP => "desktop",
        AppCapabilities::TELEMETRY => "telemetry",
        AppCapabilities::DRIVER_HW => "driver.hw",
        AppCapabilities::SYSTEM_SHELL => "sys.shell",
        AppCapabilities::CAMERA => "camera",
        _ => "unknown",
    }
}

/// Parses a canonical or manifest-style capability name into its bitflag.
pub fn cap_flag_from_name(name: &str) -> Option<u32> {
    let t = name.trim();
    if t.eq_ignore_ascii_case("appdata") || t.eq_ignore_ascii_case("storage.appdata") {
        Some(AppCapabilities::STORAGE_APPDATA)
    } else if t.eq_ignore_ascii_case("fs.read") || t.eq_ignore_ascii_case("storage.read") {
        Some(AppCapabilities::STORAGE_READ)
    } else if t.eq_ignore_ascii_case("fs.write") || t.eq_ignore_ascii_case("storage.write") {
        Some(AppCapabilities::STORAGE_WRITE)
    } else if t.eq_ignore_ascii_case("fs.apps") || t.eq_ignore_ascii_case("storage.apps") {
        Some(AppCapabilities::STORAGE_APPS)
    } else if t.eq_ignore_ascii_case("net") || t.eq_ignore_ascii_case("network") {
        Some(AppCapabilities::NETWORK)
    } else if t.eq_ignore_ascii_case("audio") {
        Some(AppCapabilities::AUDIO)
    } else if t.eq_ignore_ascii_case("capture") || t.eq_ignore_ascii_case("video") {
        Some(AppCapabilities::VIDEO_CAPTURE)
    } else if t.eq_ignore_ascii_case("camera") {
        Some(AppCapabilities::CAMERA)
    } else if t.eq_ignore_ascii_case("hw")
        || t.eq_ignore_ascii_case("hardware")
        || t.eq_ignore_ascii_case("hardware.control")
    {
        Some(AppCapabilities::HARDWARE)
    } else if t.eq_ignore_ascii_case("sys.cfg") || t.eq_ignore_ascii_case("system.config") {
        Some(AppCapabilities::SYSTEM_CONFIG)
    } else if t.eq_ignore_ascii_case("proc") || t.eq_ignore_ascii_case("process.kill") {
        Some(AppCapabilities::PROCESS_CTRL)
    } else if t.eq_ignore_ascii_case("shell") || t.eq_ignore_ascii_case("shell.exec") {
        Some(AppCapabilities::SHELL_EXEC)
    } else if t.eq_ignore_ascii_case("desktop") || t.eq_ignore_ascii_case("desktop.shortcuts") {
        Some(AppCapabilities::DESKTOP)
    } else if t.eq_ignore_ascii_case("telemetry") || t.eq_ignore_ascii_case("system.telemetry") {
        Some(AppCapabilities::TELEMETRY)
    } else if t.eq_ignore_ascii_case("sys.shell") || t.eq_ignore_ascii_case("system.shell") {
        Some(AppCapabilities::SYSTEM_SHELL)
    } else {
        None
    }
}

fn cap_human_description(flag: u32) -> String {
    let (key, fallback) = match flag {
        AppCapabilities::STORAGE_READ => (
            "perm.cap.storage_read",
            "read files across user storage",
        ),
        AppCapabilities::STORAGE_WRITE => (
            "perm.cap.storage_write",
            "create or modify files outside its sandbox",
        ),
        AppCapabilities::STORAGE_APPS => (
            "perm.cap.storage_apps",
            "install or modify system applications",
        ),
        AppCapabilities::NETWORK => (
            "perm.cap.network",
            "access network sockets and the internet",
        ),
        AppCapabilities::AUDIO => (
            "perm.cap.audio",
            "play or record system audio",
        ),
        AppCapabilities::VIDEO_CAPTURE => (
            "perm.cap.video_capture",
            "capture the screen or video streams",
        ),
        AppCapabilities::CAMERA => (
            "perm.cap.camera",
            "access the system camera device",
        ),
        AppCapabilities::HARDWARE => (
            "perm.cap.hardware",
            "query or control system hardware",
        ),
        AppCapabilities::SYSTEM_CONFIG => (
            "perm.cap.system_config",
            "change system configuration settings",
        ),
        AppCapabilities::PROCESS_CTRL => (
            "perm.cap.process_ctrl",
            "launch or terminate other processes",
        ),
        AppCapabilities::SHELL_EXEC => (
            "perm.cap.shell_exec",
            "execute system shell commands",
        ),
        AppCapabilities::DESKTOP => (
            "perm.cap.desktop",
            "manage desktop shortcuts",
        ),
        AppCapabilities::TELEMETRY => (
            "perm.cap.telemetry",
            "read system performance telemetry",
        ),
        _ => (
            "perm.cap.protected",
            "access a protected system capability",
        ),
    };
    crate::i18n::tr(key, fallback)
}

fn save_permissions_locked(entries: &[RuntimePermEntry]) {
    let mut out = String::from("# Artan OS Runtime Permission Overrides (app_id:cap:allow|deny)\n");
    for e in entries {
        out.push_str(&format!(
            "{}:{}:{}\n",
            e.app_id,
            e.cap_name,
            if e.allow { "allow" } else { "deny" }
        ));
    }
    with_system_write(|| {
        let _ = fs::write_file(PERMISSIONS_CFG_PATH, out.as_bytes());
    });
}

/// Loads persisted runtime permission decisions from `/Data/System/permissions.cfg`.
pub fn init_permissions() {
    let mut loaded = Vec::new();
    if let Ok(bytes) = fs::read_file(PERMISSIONS_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for line in txt.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let parts: Vec<&str> = trimmed.split(':').collect();
                if parts.len() == 3 && !parts[0].is_empty() {
                    if let Some(flag) = cap_flag_from_name(parts[1]) {
                        let allow = parts[2].eq_ignore_ascii_case("allow")
                            || parts[2].eq_ignore_ascii_case("true")
                            || parts[2] == "1";
                        loaded.push(RuntimePermEntry {
                            app_id: String::from(parts[0]),
                            cap_name: String::from(cap_name_from_flag(flag)),
                            cap_flag: flag,
                            allow,
                        });
                    }
                }
            }
        }
    }
    let count = loaded.len();
    *RUNTIME_PERMS.lock() = loaded;
    serial_println!(
        "[SECURITY] Loaded {} persisted runtime permission override(s).",
        count
    );
}

/// Looks up any persisted runtime permission override for `(app_id, cap_flag)`.
pub fn check_runtime_permission(app_id: &str, cap_flag: u32) -> PermDecision {
    if app_id.is_empty() {
        return PermDecision::Undecided;
    }
    let perms = RUNTIME_PERMS.lock();
    for e in perms.iter() {
        if e.app_id.eq_ignore_ascii_case(app_id) && e.cap_flag == cap_flag {
            return if e.allow {
                PermDecision::Allowed
            } else {
                PermDecision::Denied
            };
        }
    }
    PermDecision::Undecided
}

/// Persists a runtime permission decision (`allow` or `deny`) and updates live Ring 3 tasks immediately.
pub fn set_runtime_permission(
    app_id: &str,
    cap_flag: u32,
    allow: bool,
) -> Result<(), &'static str> {
    let clean_app = app_id.trim();
    if clean_app.is_empty() || clean_app.contains(':') {
        return Err("Invalid application ID");
    }
    let cname = cap_name_from_flag(cap_flag);
    if cname == "unknown" {
        return Err("Unknown capability flag");
    }
    let snapshot = {
        let mut perms = RUNTIME_PERMS.lock();
        if let Some(existing) = perms
            .iter_mut()
            .find(|e| e.app_id.eq_ignore_ascii_case(clean_app) && e.cap_flag == cap_flag)
        {
            existing.allow = allow;
        } else {
            perms.push(RuntimePermEntry {
                app_id: String::from(clean_app),
                cap_name: String::from(cname),
                cap_flag,
                allow,
            });
        }
        perms.clone()
    };
    save_permissions_locked(&snapshot);
    let updated = crate::task::update_app_capability(clean_app, cap_flag, allow);
    serial_println!(
        "[PERM] {} '{}' for '{}' (live tasks updated={})",
        if allow { "GRANTED" } else { "DENIED" },
        cname,
        clean_app,
        updated
    );
    Ok(())
}

/// Clears runtime permission overrides for `app_id` (or all apps when `None`).
pub fn reset_runtime_permissions(app_id: Option<&str>) {
    let snapshot = {
        let mut perms = RUNTIME_PERMS.lock();
        if let Some(target) = app_id {
            perms.retain(|e| !e.app_id.eq_ignore_ascii_case(target));
        } else {
            perms.clear();
        }
        perms.clone()
    };
    PENDING_PERM_PROMPTS.lock().clear();
    save_permissions_locked(&snapshot);
}

/// Returns all persisted runtime permission rules as `(app_id, cap_name, allow)`.
pub fn list_runtime_permissions() -> Vec<(String, String, bool)> {
    RUNTIME_PERMS
        .lock()
        .iter()
        .map(|e| (e.app_id.clone(), e.cap_name.clone(), e.allow))
        .collect()
}

/// Returns the number of active persisted runtime permission overrides.
pub fn runtime_permissions_count() -> usize {
    RUNTIME_PERMS.lock().len()
}

/// Removes an answered `(app_id, cap_name)` prompt from the pending deduplication set.
pub fn clear_pending_prompt(app_id: &str, cap_name: &str) {
    let mut pend = PENDING_PERM_PROMPTS.lock();
    pend.retain(|(a, c)| !(a.eq_ignore_ascii_case(app_id) && c.eq_ignore_ascii_case(cap_name)));
}

/// Queues a Layer 5 Security Confirmation Dialog asking the user whether to grant `cap_flag` to `app_id`.
/// Returns `true` if a new prompt was queued (deduplicates concurrent prompts for the same pair).
pub fn request_runtime_permission_prompt(app_id: &str, cap_flag: u32, op_detail: &str) -> bool {
    let clean_app = app_id.trim();
    let cname = cap_name_from_flag(cap_flag);
    if clean_app.is_empty() || cname == "unknown" {
        return false;
    }
    {
        let mut pend = PENDING_PERM_PROMPTS.lock();
        if pend
            .iter()
            .any(|(a, c)| a.eq_ignore_ascii_case(clean_app) && c.eq_ignore_ascii_case(cname))
        {
            return false;
        }
        if pend.len() < 16 {
            pend.push((String::from(clean_app), String::from(cname)));
        }
    }

    let desc = cap_human_description(cap_flag);
    let req_line = crate::i18n::tr_fmt(
        "perm.request_line",
        "Application '{app}' wants permission to {desc} (capability: {cap}, op: {op}).",
        &[
            ("app", clean_app),
            ("desc", desc.as_str()),
            ("cap", cname),
            ("op", op_detail),
        ],
    );
    let req_q = crate::i18n::tr(
        "perm.request_question",
        "Allow this application to proceed?",
    );
    let body = format!("{}\n\n{}", req_line, req_q);
    crate::ui::request_dialog(crate::ui::dialog::DialogRequest::AdminAuth {
        tag: format!("perm:{}:{}", clean_app, cname),
        title: crate::i18n::tr("perm.title", "Permission Request"),
        prompt: body,
        app_name: format!("{} ({})", clean_app, cname),
    });
    serial_println!(
        "[PERM] Queued interactive permission prompt for '{}' requesting '{}' ({}).",
        clean_app,
        cname,
        op_detail
    );
    true
}
