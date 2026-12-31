use alloc::format;

use libartan::settings::AppSettings;

pub const TAG_OPEN: u32 = 1;

pub const CTX_WP: u32 = 1;
pub const CTX_ROTATE_CW: u32 = 2;
pub const CTX_ROTATE_CCW: u32 = 3;
pub const CTX_FLIP_H: u32 = 4;
pub const CTX_FLIP_V: u32 = 5;
pub const CTX_FIT: u32 = 6;
pub const CTX_GRID: u32 = 7;
pub const CTX_INFO: u32 = 8;
pub const CTX_FS: u32 = 9;
pub const CTX_COPY_PATH: u32 = 10;
pub const CTX_OPEN: u32 = 11;

pub const MAX_DECODE_W: u32 = 1280;
pub const MAX_DECODE_H: u32 = 800;

pub const DEFAULT_DIR_CHOICES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotosSettingsCat {
    Viewing,
    Gallery,
    Shortcuts,
}

#[derive(Debug, Clone, Copy)]
pub struct PhotoFileStats {
    pub size: u64,
    pub mtime: Option<(u16, u8, u8, u8, u8)>,
}

#[derive(Debug, Clone)]
pub struct PhotosPrefs {
    /// `0=Pictures, 1=Wallpapers, 2=System Images, 3=Screenshots`
    pub default_dir_idx: usize,
    pub start_in_grid: bool,
    pub zoom_step_pct: i32,
    pub show_checkerboard: bool,
    pub open_info_on_start: bool,
    pub slideshow_secs: i32,
    pub slideshow_loop: bool,
    /// `0=Small (116x88), 1=Medium (148x110), 2=Large (186x136)`
    pub thumb_size_idx: usize,
    pub notify_wallpaper: bool,
}

impl PhotosPrefs {
    pub fn defaults() -> Self {
        Self {
            default_dir_idx: 0,
            start_in_grid: false,
            zoom_step_pct: 25,
            show_checkerboard: true,
            open_info_on_start: false,
            slideshow_secs: 4,
            slideshow_loop: true,
            thumb_size_idx: 1,
            notify_wallpaper: true,
        }
    }

    pub fn grid_cell_dims(&self) -> (i32, i32) {
        match self.thumb_size_idx {
            0 => (116, 88),
            2 => (186, 136),
            _ => (148, 110),
        }
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        Self {
            default_dir_idx: store
                .get_i32("default_dir_idx", d.default_dir_idx as i32)
                .clamp(0, (DEFAULT_DIR_CHOICES - 1) as i32) as usize,
            start_in_grid: store.get_bool("start_in_grid", d.start_in_grid),
            zoom_step_pct: store
                .get_i32("zoom_step_pct", d.zoom_step_pct)
                .clamp(5, 50),
            show_checkerboard: store.get_bool("show_checkerboard", d.show_checkerboard),
            open_info_on_start: store.get_bool("open_info_on_start", d.open_info_on_start),
            slideshow_secs: store
                .get_i32("slideshow_secs", d.slideshow_secs)
                .clamp(1, 30),
            slideshow_loop: store.get_bool("slideshow_loop", d.slideshow_loop),
            thumb_size_idx: store
                .get_i32("thumb_size_idx", d.thumb_size_idx as i32)
                .clamp(0, 2) as usize,
            notify_wallpaper: store.get_bool("notify_wallpaper", d.notify_wallpaper),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        store.set(
            "default_dir_idx",
            format!("{}", self.default_dir_idx.min(DEFAULT_DIR_CHOICES - 1)),
        );
        store.set(
            "start_in_grid",
            if self.start_in_grid { "true" } else { "false" },
        );
        store.set(
            "zoom_step_pct",
            format!("{}", self.zoom_step_pct.clamp(5, 50)),
        );
        store.set(
            "show_checkerboard",
            if self.show_checkerboard {
                "true"
            } else {
                "false"
            },
        );
        store.set(
            "open_info_on_start",
            if self.open_info_on_start {
                "true"
            } else {
                "false"
            },
        );
        store.set(
            "slideshow_secs",
            format!("{}", self.slideshow_secs.clamp(1, 30)),
        );
        store.set(
            "thumb_size_idx",
            format!("{}", self.thumb_size_idx.min(2)),
        );
        store.set(
            "slideshow_loop",
            if self.slideshow_loop { "true" } else { "false" },
        );
        store.set(
            "notify_wallpaper",
            if self.notify_wallpaper {
                "true"
            } else {
                "false"
            },
        );
        let _ = store.save();
    }
}
