//! # Application Store Data Models, Routes & Hit Actions (`src/models/store_model.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{Rect, WidgetId};

pub const SIDEBAR_W: i32 = 216;
pub const FOOTER_H: i32 = 28;

pub const TAB_DISCOVER: usize = 0;
pub const TAB_INSTALLED: usize = 1;
pub const TAB_DEVELOPERS: usize = 2;
pub const TAB_DEV_STUDIO: usize = 3;
pub const TAB_SETTINGS: usize = 4;

pub const CATEGORIES: [&str; 9] = [
    "All",
    "Productivity",
    "Utilities",
    "Media",
    "System",
    "Developer",
    "Games",
    "Graphics",
    "Internet",
];

// ── Native Dialog Tags ─────────────────────────────────────────────────────
pub const TAG_DEV_REG_HANDLE: u32 = 201;
pub const TAG_DEV_REG_EMAIL: u32 = 202;
pub const TAG_DEV_REG_PASS: u32 = 203;
pub const TAG_DEV_REG_NAME: u32 = 204;
pub const TAG_DEV_LOGIN_ID: u32 = 205;
pub const TAG_DEV_LOGIN_PASS: u32 = 206;
pub const TAG_DEV_PUB_FILE: u32 = 207;
pub const TAG_DEV_PUB_SUMMARY: u32 = 208;
pub const TAG_DEV_EDIT_NAME: u32 = 209;
pub const TAG_DEV_EDIT_BIO: u32 = 210;
pub const TAG_DEV_EDIT_WEB: u32 = 211;
pub const TAG_STORE_URL: u32 = 212;
pub const TAG_APP_UNINSTALL: u32 = 213;
pub const TAG_DEV_UNPUBLISH: u32 = 214;

/// Active screen route in Store navigation stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreRoute {
    Tab(usize),
    AppDetail(String),
    DeveloperPage(String),
}

/// Summary card record for a Store application.
#[derive(Debug, Clone)]
pub struct StoreAppItem {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub dev_handle: String,
    pub dev_name: String,
    pub dev_verified: bool,
    pub downloads: u64,
    pub size: u64,
    pub sig_status: String,
    pub summary: String,
    pub published: bool,
    pub installed_version: String,
    pub update_available: bool,
}

/// Release history row for an application.
#[derive(Debug, Clone)]
pub struct StoreRelease {
    pub version: String,
    pub size: u64,
    pub released_at: String,
    pub changelog: String,
}

/// Full detail view record for one application.
#[derive(Debug, Clone, Default)]
pub struct StoreAppDetail {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub summary: String,
    pub description: String,
    pub changelog: String,
    pub min_os_version: String,
    pub permissions: String,
    pub website: String,
    pub dev_handle: String,
    pub dev_name: String,
    pub dev_verified: bool,
    pub package_size: u64,
    pub signature_status: String,
    pub downloads: u64,
    pub updated_at: String,
    pub installed_version: String,
    pub update_available: bool,
    pub releases: Vec<StoreRelease>,
}

/// Directory item for a registered Store developer.
#[derive(Debug, Clone)]
pub struct DeveloperItem {
    pub handle: String,
    pub display_name: String,
    pub verified: bool,
    pub country: String,
    pub app_count: u32,
    pub total_downloads: u64,
    pub bio: String,
    pub website: String,
}

/// Public Developer Profile page with all published apps.
#[derive(Debug, Clone, Default)]
pub struct DeveloperPageData {
    pub handle: String,
    pub display_name: String,
    pub email: String,
    pub verified: bool,
    pub bio: String,
    pub website: String,
    pub country: String,
    pub ed25519_pubkey: String,
    pub created_at: String,
    pub app_count: u32,
    pub total_downloads: u64,
    pub apps: Vec<StoreAppItem>,
}

/// Local developer session summary.
#[derive(Debug, Clone, Default)]
pub struct DevSessionState {
    pub logged_in: bool,
    pub handle: String,
    pub display_name: String,
    pub email: String,
    pub verified: bool,
}

/// Locally installed `.artapp` entry cross-checked against Store catalog.
#[derive(Debug, Clone)]
pub struct InstalledAppItem {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub path: String,
    pub size: u64,
    pub is_critical: bool,
    pub store_version: String,
    pub update_available: bool,
}

/// Declarative action bound to a rendered interactive hit region inside `VIEWPORT`.
#[derive(Debug, Clone)]
pub enum HitAction {
    Back,
    SelectCategory(usize),
    OpenApp(String),
    OpenDevPage(String),
    InstallApp(String),
    UninstallPrompt(String, String),
    LaunchApp(String),
    DevRegisterStart,
    DevLoginStart,
    DevLogout,
    DevPublishPick,
    DevEditName,
    DevEditBio,
    DevEditWebsite,
    DevUnpublishPrompt(String, String),
    DevOpenMyPage,
    EditServerUrl,
    RetryConnection,
    OpenSettings,
}

/// Active asynchronous background shell job being polled by `StoreWindow::onTick`.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum PendingJobKind {
    Catalog,
    Developers,
    AppDetail(String),
    DevPage(String),
    DevMe,
    DevApps,
    InstallApp(String),
    DevRegister,
    DevLogin,
    DevPublish,
}

/// Rendered interactive rectangle inside the scrollable viewport.
#[derive(Debug, Clone)]
pub struct HitRect {
    pub id: WidgetId,
    pub rect: Rect,
    pub action: HitAction,
}

/// Dynamic widget ID base for viewport hit regions (kept far away from `artan_ids!`).
pub const HIT_ID_BASE: WidgetId = 5000;
