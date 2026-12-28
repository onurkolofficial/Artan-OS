//! # Compile-Time & Runtime UI Element Identifiers (`artan-ui/src/id.rs`)
//!
//! Provides zero-allocation FNV-1a 32-bit element identifiers usable both as
//! string literals (`tree.getById("view_id")`) and compile-time typed constants
//! (`tree.getById(id::VIEW_ID)`).

use alloc::string::String;

use crate::state::WidgetId;

const FNV_OFFSET_BASIS: u32 = 2_166_136_261;
const FNV_PRIME: u32 = 16_777_619;

/// Computes a deterministic non-zero 32-bit FNV-1a [`WidgetId`] from an element name.
///
/// Evaluates at compile time inside `const` declarations (`pub const BTN_SAVE: WidgetId = ui_id("btn.save")`)
/// and produces the exact same ID at runtime when called with `"btn.save"`.
#[inline]
pub const fn ui_id(name: &str) -> WidgetId {
    let bytes = name.as_bytes();
    let mut h = FNV_OFFSET_BASIS;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(FNV_PRIME);
        i += 1;
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Computes a deterministic non-zero [`WidgetId`] for dynamic indexed elements
/// (such as list rows, tabs, or history entries) without manual numeric offsets.
#[inline]
pub const fn ui_id_indexed(prefix: &str, index: usize) -> WidgetId {
    let bytes = prefix.as_bytes();
    let mut h = FNV_OFFSET_BASIS;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(FNV_PRIME);
        i += 1;
    }
    h ^= b'#' as u32;
    h = h.wrapping_mul(FNV_PRIME);
    let idx_bytes = (index as u64).to_le_bytes();
    let mut j = 0;
    while j < idx_bytes.len() {
        h ^= idx_bytes[j] as u32;
        h = h.wrapping_mul(FNV_PRIME);
        j += 1;
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Trait implemented for both [`WidgetId`] constants (`id::VIEW_ID`) and string names (`"view_id"`),
/// allowing unified `tree.getById(id::VIEW_ID)` and `tree.getById("view_id")` lookups.
pub trait IntoUiId {
    fn into_ui_id(self) -> WidgetId;
}

impl IntoUiId for WidgetId {
    #[inline]
    fn into_ui_id(self) -> WidgetId {
        self
    }
}

impl IntoUiId for &str {
    #[inline]
    fn into_ui_id(self) -> WidgetId {
        ui_id(self)
    }
}

impl IntoUiId for &String {
    #[inline]
    fn into_ui_id(self) -> WidgetId {
        ui_id(self.as_str())
    }
}

/// Declares compile-time UI element identifier constants backed by [`ui_id`].
///
/// ```ignore
/// artan_ids! {
///     TOOLBAR  = "main.toolbar",
///     BTN_SAVE = "toolbar.save",
/// }
/// ```
#[macro_export]
macro_rules! artan_ids {
    ( $( $name:ident = $key:expr ),* $(,)? ) => {
        $(
            pub const $name: $crate::WidgetId = $crate::ui_id($key);
        )*
    };
}
