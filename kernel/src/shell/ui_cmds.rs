//! # Desktop, UI, Audio, Video & Input Shell Commands (`kernel/src/shell/ui_cmds.rs`)

use alloc::string::String;
use core::fmt::Write;

use crate::drivers::{rtc, timer};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::serial_println;
use crate::ui;

use super::{current_dir, resolve_in_paths, resolve_path, ShellSink, SinkWriter};

pub(super) fn try_exec(
    cmd: &str,
    rest: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<Option<u64>> {
    let _ = blocking_fg;
    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);
    let _ = (text_primary, ok_green, dir_cyan, warn_amber);

    match cmd {
        "panel" => {
            if rest.is_empty() {
                let cur = ui::panel::current_mode();
                let fl = ui::panel::is_floating();
                let dm = ui::panel::current_dock_mode();
                let dw = ui::panel::current_dock_width();
                let da = ui::panel::current_dock_align();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Panel: {} ({}), floating={}, dock={}, width={}, align={} | Config: {}",
                    cur.as_cfg_str(),
                    cur.label(),
                    fl,
                    dm.as_cfg_str(),
                    dw.as_cfg_str(),
                    da.as_cfg_str(),
                    ui::panel::DESKTOP_CFG_PATH
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: panel <top|bottom|both | float [on|off] | dock <icon|title> | dockwidth <full|content> | dockalign <left|center|right>>"
                );
            } else if rest.eq_ignore_ascii_case("float") || rest.eq_ignore_ascii_case("floating") {
                let next = !ui::panel::is_floating();
                ui::request_panel_floating(next);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Floating panel mode -> {}",
                    if next { "ON (Floating)" } else { "OFF (Docked)" }
                );
            } else if let Some(arg) = rest.strip_prefix("float ") {
                if let Some(fl) = ui::constants::parse_bool_flag(arg) {
                    ui::request_panel_floating(fl);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Floating panel mode -> {}",
                        if fl { "ON (Floating)" } else { "OFF (Docked)" }
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel float <on | off>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("dock ")
                .or_else(|| rest.strip_prefix("dockbar "))
            {
                if let Some(dm) = ui::panel::DockDisplayMode::from_name(arg) {
                    ui::request_dock_mode(dm);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Dockbar mode -> '{}' ({})",
                        dm.as_cfg_str(),
                        dm.label()
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel dock <icon | title>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("dockwidth ")
                .or_else(|| rest.strip_prefix("width "))
            {
                if let Some(dw) = ui::panel::DockWidthMode::from_name(arg) {
                    ui::request_dock_width(dw);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Dockbar width -> '{}' ({})",
                        dw.as_cfg_str(),
                        dw.label()
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel dockwidth <full | content>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("dockalign ")
                .or_else(|| rest.strip_prefix("align "))
            {
                if let Some(da) = ui::panel::DockAlignment::from_name(arg) {
                    ui::request_dock_align(da);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Dockbar alignment -> '{}' ({})",
                        da.as_cfg_str(),
                        da.label()
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: panel dockalign <left | center | right>"
                    );
                }
            } else if let Some(arg) = rest
                .strip_prefix("kbd ")
                .or_else(|| rest.strip_prefix("keyboard "))
            {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    ui::set_panel_show_kbd(en);
                    let state_lbl = if en {
                        crate::i18n::tr("common.on", "On")
                    } else {
                        crate::i18n::tr("common.off", "Off")
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.panel.status_kbd",
                        "Panel keyboard indicator: {val}",
                        &[("val", &state_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel kbd <on | off>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("battery ")
                .or_else(|| rest.strip_prefix("batpct "))
            {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    ui::set_panel_show_battery_pct(en);
                    let state_lbl = if en {
                        crate::i18n::tr("common.on", "On")
                    } else {
                        crate::i18n::tr("common.off", "Off")
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.panel.status_bat_pct",
                        "Panel battery percentage: {val}",
                        &[("val", &state_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel battery <on | off>");
                }
            } else if let Some(mode) = ui::panel::PanelMode::from_name(rest) {
                ui::request_panel_mode(mode);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Panel layout -> '{}' ({})",
                    mode.as_cfg_str(),
                    mode.label()
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown panel option '{}'. Choose: top, bottom, both, float [on|off]",
                    rest
                );
            }
        }
        "open" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: open <app | /vfs/path>  (apps: terminal, filemanager, monitor, settings, devices, uikit, notepad, photos, clock, video, media, archive, capture, calculator)"
                );
                return Some(None);
            }
            let (first, tail) = match rest.split_once(' ') {
                Some((a, b)) => (a.trim(), b.trim()),
                None => (rest.trim(), ""),
            };
            let apps = &crate::constants::PATH.APP;
            let direct_app = match first.to_ascii_lowercase().as_str() {
                "notepad" | "editor" => Some(apps.NOTEPAD),
                "photos" | "image" => Some(apps.PHOTOS),
                "clock" => Some(apps.CLOCK),
                "video" => Some(apps.VIDEO),
                "media" | "music" => Some(apps.MEDIA),
                "archive" | "zip" | "tar" | "unzip" => Some(apps.ARCHIVE),
                "capture" => Some(apps.CAPTURE),
                "camera" | "cam" => Some("/System/Apps/camera.artapp"),
                "calculator" | "calc" => Some("/System/Apps/calculator.artapp"),
                _ => None,
            };
            if let Some(pkg) = direct_app {
                let resolved_arg = if tail.is_empty() {
                    String::new()
                } else {
                    resolve_path(tail)
                };
                match crate::task::artapp::spawn_artapp_from_vfs(pkg, &resolved_arg) {
                    Ok((pid, _)) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Opened {} (PID={})", pkg, pid);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Failed to open {}: {}", pkg, e);
                    }
                }
            } else if let Some(kind) = ui::lifecycle::BuiltinAppKind::from_name(rest) {
                ui::request_spawn_app(kind);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Opening window: {:?}", kind);
            } else if !first.contains('/')
                && matches!(resolve_in_paths(first), Some((_, false)))
            {
                if let Some((pkg, false)) = resolve_in_paths(first) {
                    let resolved_arg = if tail.is_empty() {
                        String::new()
                    } else {
                        resolve_path(tail)
                    };
                    match crate::task::artapp::spawn_artapp_from_vfs(&pkg, &resolved_arg) {
                        Ok((pid, _)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Opened {} (PID={})", pkg, pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Failed to open {}: {}", pkg, e);
                        }
                    }
                }
            } else {
                // Phase 19D: MIME file-type association launch for any VFS file or directory path!
                let path = resolve_path(rest);
                let low = path.to_ascii_lowercase();
                let assoc: Option<(&'static str, &str)> = if low.ends_with(".artapp") {
                    None
                } else if fs::dir_exists(&path) {
                    Some((apps.FILE_MANAGER, path.as_str()))
                } else if crate::image::is_supported_extension(&path) {
                    Some((apps.PHOTOS, path.as_str()))
                } else if crate::video::is_video_extension(&path) {
                    Some((apps.VIDEO, path.as_str()))
                } else if crate::audio::is_audio_extension(&path) {
                    Some((apps.MEDIA, path.as_str()))
                } else if low.ends_with(".zip")
                    || low.ends_with(".tar")
                    || low.ends_with(".tgz")
                    || low.ends_with(".tar.gz")
                    || low.ends_with(".gz")
                    || low.ends_with(".iso")
                    || low.ends_with(".rar")
                    || low.ends_with(".cpio")
                {
                    Some((apps.ARCHIVE, path.as_str()))
                } else if fs::read_file(&path).is_ok() {
                    Some((apps.NOTEPAD, path.as_str()))
                } else {
                    None
                };

                if low.ends_with(".artapp") {
                    match crate::task::artapp::spawn_artapp_from_vfs(&path, "") {
                        Ok((pid, _)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Launched {} (PID={})", path, pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Launch error: {}", e);
                        }
                    }
                } else if !fs::dir_exists(&path) {
                    if let Some(handler) = crate::ui::file_assoc::resolve_file_handler(&path) {
                        match crate::ui::file_assoc::launch_with_handler(&handler, &path) {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Opened '{}' (PID={})",
                                    path,
                                    pid
                                );
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Launch error: {}", e);
                            }
                        }
                    } else if fs::read_file(&path).is_ok() {
                        crate::ui::shell_svc::queue_action(
                            crate::ui::shell_svc::ShellPendingAction::OpenPath(path.clone()),
                        );
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Opening '{}' (Open With dialog)...",
                            path
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Unknown app or file '{}'. Try: notepad, photos, clock, video, media, archive, settings, terminal, filemanager, devices",
                            rest
                        );
                    }
                } else if let Some((pkg, arg)) = assoc {
                    match crate::task::artapp::spawn_artapp_from_vfs(pkg, arg) {
                        Ok((pid, _)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Opened '{}' via {} (PID={})", path, pkg, pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "MIME launch error: {}", e);
                        }
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown app or file '{}'. Try: notepad, photos, clock, video, media, archive, settings, terminal, filemanager, devices",
                        rest
                    );
                }
            }
        }
        "theme" | "tema" => {
            if rest.is_empty() {
                let cur = ui::theme::current_theme_mode();
                let acc = ui::ipc::current_shared_theme().accent;
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Theme: {} ({}) Accent: #{:06X} | Usage: theme <dark|light|toggle|accent #RRGGBB|accent default>",
                    cur.as_cfg_str(),
                    cur.label(),
                    acc & 0x00FF_FFFF
                );
            } else if let Some(arg) = rest.strip_prefix("accent").map(str::trim) {
                if arg.is_empty() {
                    let acc = ui::ipc::current_shared_theme().accent;
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Accent: #{:06X}", acc & 0x00FF_FFFF);
                } else if arg.eq_ignore_ascii_case("default") || arg.eq_ignore_ascii_case("reset") {
                    ui::request_accent_color(None);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Accent color reset to theme default.");
                } else if let Some(rgb) = ui::theme::parse_hex_rgb24(arg) {
                    ui::request_accent_color(Some(rgb));
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Accent color updated -> #{:06X}", rgb);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Invalid accent color '{}'. Use #RRGGBB or 'default'.",
                        arg
                    );
                }
            } else if rest.eq_ignore_ascii_case("toggle") {
                let next = ui::theme::current_theme_mode().toggle();
                ui::request_theme_mode(next);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Theme switched -> '{}' ({})",
                    next.as_cfg_str(),
                    next.label()
                );
            } else if let Some(tmode) = ui::theme::ThemeMode::from_name(rest) {
                ui::request_theme_mode(tmode);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Theme switched -> '{}' ({})",
                    tmode.as_cfg_str(),
                    tmode.label()
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown theme '{}'. Choose: dark, light, toggle",
                    rest
                );
            }
        }
        "start" | "menu" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                ui::request_toggle_start_menu();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Toggled Artan Start Menu.");
            } else {
                let mut upd = ui::PendingLauncherUpdate {
                    open: None,
                    display: None,
                    view: None,
                    sort: None,
                    icon_size: None,
                };
                let mut valid = true;
                for tok in trimmed.split_whitespace() {
                    if tok.eq_ignore_ascii_case("open") {
                        upd.open = Some(true);
                    } else if tok.eq_ignore_ascii_case("close") {
                        upd.open = Some(false);
                    } else if let Some(d) = ui::start_menu::LauncherDisplayMode::from_name(tok) {
                        upd.display = Some(d);
                    } else if let Some(v) = ui::start_menu::LauncherViewMode::from_name(tok) {
                        upd.view = Some(v);
                    } else if let Some(s) = ui::start_menu::LauncherSortMode::from_name(tok) {
                        upd.sort = Some(s);
                    } else if let Some(sz) = ui::start_menu::LauncherIconSize::from_name(tok) {
                        upd.icon_size = Some(sz);
                    } else {
                        valid = false;
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Unknown start option '{}'. Options: open|close, panel|fullscreen, list|grid, alphabet|flat, small|medium|large",
                            tok
                        );
                        break;
                    }
                }
                if valid {
                    ui::request_launcher_update(upd);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Updated Artan Start Menu ({}).", trimmed);
                }
            }
        }
        "calendar" | "takvim" => {
            ui::request_toggle_calendar();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Toggled Artan Calendar Popup.");
        }
        "quick" | "hizli" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                ui::request_toggle_quick_settings();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Toggled Artan Quick Settings.");
            } else if let Some(arg) = trimmed.strip_prefix("fullscreen").map(str::trim) {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    ui::request_quick_config(Some(en), None);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Quick Settings fullscreen panel -> {}",
                        if en { "ON" } else { "OFF" }
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: quick fullscreen <on|off>");
                }
            } else if let Some(arg) = trimmed
                .strip_prefix("cols")
                .or_else(|| trimmed.strip_prefix("columns"))
                .map(str::trim)
            {
                if let Ok(n) = arg.parse::<u8>() {
                    if (1..=3).contains(&n) {
                        ui::request_quick_config(None, Some(n));
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Quick Settings button column count -> {}",
                            n
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: quick cols <1|2|3>");
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: quick cols <1|2|3>");
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: quick [fullscreen <on|off> | cols <1|2|3>]"
                );
            }
        }
        "notify" | "bildirim" => {
            let arg = rest.trim();
            if arg.is_empty() || arg.eq_ignore_ascii_case("toggle") {
                ui::request_toggle_notifications();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Toggled Notification Center (unread={}, dnd={}).",
                    ui::notifications::unread_count(),
                    ui::notifications::is_dnd()
                );
            } else if arg.eq_ignore_ascii_case("clear") {
                ui::notifications::clear_all();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Cleared all notifications.");
            } else if arg.eq_ignore_ascii_case("dnd") {
                let state = ui::notifications::toggle_dnd();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Do Not Disturb -> {}",
                    if state { "ON" } else { "OFF" }
                );
            } else if let Some(val) = arg.strip_prefix("dnd ") {
                if let Some(en) = ui::constants::parse_bool_flag(val) {
                    ui::notifications::set_dnd(en);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Do Not Disturb -> {}",
                        if en { "ON" } else { "OFF" }
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: notify dnd <on | off>");
                }
            } else if arg.eq_ignore_ascii_case("policy_raw") {
                for id in ui::notifications::blocked_apps_snapshot() {
                    let _ = writeln!(SinkWriter(sink), "BLOCKED|{}", id);
                }
            } else if let Some(app_id) = arg.strip_prefix("allow ") {
                match ui::notifications::set_app_allowed(app_id.trim(), true) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Notifications allowed for '{}'.",
                            app_id.trim()
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "notify allow error: {}", e);
                    }
                }
            } else if let Some(app_id) = arg.strip_prefix("block ") {
                match ui::notifications::set_app_allowed(app_id.trim(), false) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Notifications blocked for '{}'.",
                            app_id.trim()
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "notify block error: {}", e);
                    }
                }
            } else if arg.eq_ignore_ascii_case("reset") {
                ui::notifications::reset_app_policies();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Reset all application notification permissions."
                );
            } else if let Some(app_id) = arg.strip_prefix("test ") {
                let target = app_id.trim();
                let id = ui::notifications::push_from_app(
                    target,
                    target,
                    "Test Notification",
                    "Notification permission check",
                    ui::notifications::NotifyTone::Info,
                );
                if id == 0 {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Notification suppressed (app '{}' is blocked).",
                        target
                    );
                } else {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Test notification #{} sent for '{}'.",
                        id,
                        target
                    );
                }
            } else {
                let (title, body) = match arg.find('|') {
                    Some(pos) => (arg[..pos].trim(), arg[pos + 1..].trim()),
                    None => ("Artan OS", arg),
                };
                let id = ui::notifications::push(
                    "Shell",
                    if title.is_empty() { "Artan OS" } else { title },
                    body,
                    ui::notifications::NotifyTone::Info,
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Notification #{} sent.", id);
            }
        }
        "capture" => {
            ui::request_open_capture(rest.trim());
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Opening Artan Capture (Screenshot & Screen Recorder).");
        }
        "camera" => {
            let sub = rest.trim();
            if sub.eq_ignore_ascii_case("photo") {
                match crate::drivers::camera::capture_photo() {
                    Ok(p) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Camera photo saved: {}", p);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Camera photo failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("status") {
                let s = crate::drivers::camera::snapshot();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Camera: {} | {}x{} @ {} FPS | Ready={} | Streaming={} | Recording={}",
                    s.device_name, s.width, s.height, s.fps, s.driver_ready, s.streaming, s.recording
                );
            } else {
                let _ = crate::task::artapp::spawn_artapp_from_vfs("/System/Apps/camera.artapp", "");
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Opening Artan Camera.");
            }
        }
        "record" | "rec" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("status");
            if sub.eq_ignore_ascii_case("stop") {
                crate::video::queue_request(crate::video::CaptureRequest::StopRecording);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Stopping screen recording and saving .avi...");
            } else if sub.eq_ignore_ascii_case("start") {
                let mut region = false;
                let mut fps = 8u32;
                for tok in parts {
                    if tok.eq_ignore_ascii_case("region") || tok.eq_ignore_ascii_case("area") {
                        region = true;
                    } else if let Ok(v) = tok.parse::<u32>() {
                        fps = v.clamp(4, 15);
                    }
                }
                if region {
                    crate::video::queue_request(crate::video::CaptureRequest::SelectRegion {
                        after_action: 2,
                        fps,
                        hide_capture_win: false,
                    });
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Drag on screen to select recording region ({} FPS .avi)...",
                        fps
                    );
                } else {
                    crate::video::queue_request(crate::video::CaptureRequest::StartRecording {
                        region: None,
                        fps,
                    });
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Started full-screen .avi recording at {} FPS (run 'record stop' or click REC pill to save).",
                        fps
                    );
                }
            } else {
                let st = crate::video::snapshot_status();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Recorder: active={} | elapsed={}ms | frames={} | est={}KB | last='{}'",
                    st.recording,
                    st.elapsed_ms,
                    st.frame_count,
                    (st.est_bytes + 512) / 1024,
                    st.last_saved_path
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: record <start [full|region] [fps] | stop | status>"
                );
            }
        }
        "video" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("");
            let path_raw = parts.next().unwrap_or("");
            if sub.eq_ignore_ascii_case("info") && !path_raw.is_empty() {
                let full = resolve_path(path_raw);
                match crate::video::probe_video_vfs(&full) {
                    Ok(info) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Video '{}': {} ({}) {}x{} @ {} FPS | {} frames ({} ms) | playable={}",
                            full,
                            info.format.as_str(),
                            info.codec,
                            info.width,
                            info.height,
                            info.fps,
                            info.frame_count,
                            info.duration_ms,
                            info.playable
                        );
                        serial_println!(
                            "[VIDEO] '{}' -> {} ({}) {}x{} @ {}fps frames={} playable={}",
                            full,
                            info.format.as_str(),
                            info.codec,
                            info.width,
                            info.height,
                            info.fps,
                            info.frame_count,
                            info.playable
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "video info error: {}", e);
                    }
                }
            } else {
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Supported extensions: .avi (MJPG/RGB), .mjpeg/.mjpg, .y4m, .artvid, .mp4/.mov/.mkv/.webm"
                );
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: video info <path>  (Dedicated video.artapp player planned for Phase 19B)"
                );
            }
        }
        "screenshot" | "ss" => {
            let arg = rest.trim();
            if arg.eq_ignore_ascii_case("region") || arg.eq_ignore_ascii_case("area") {
                ui::request_screenshot(true);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Drag on screen to capture region PNG (Esc / Right-Click to cancel)."
                );
            } else if arg.is_empty() || arg.eq_ignore_ascii_case("full") {
                ui::request_screenshot(false);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Capturing full-screen PNG to {}/Pictures/...",
                    crate::security::active_user().home_dir
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: screenshot [full | region]");
            }
        }
        "dialog" => {
            let sub = rest.split_whitespace().next().unwrap_or("");
            match sub {
                "info" | "" => {
                    ui::request_dialog(ui::dialog::DialogRequest::Message {
                        tag: String::from("shell_info"),
                        tone: ui::dialog::DialogTone::Info,
                        title: String::from("Artan UI Info"),
                        body: String::from("Artan UI Modal Dialog system is active.\nClick OK or press Enter to dismiss."),
                    });
                }
                "confirm" => {
                    ui::request_dialog(ui::dialog::DialogRequest::Confirm {
                        tag: String::from("shell_confirm"),
                        tone: ui::dialog::DialogTone::Question,
                        title: String::from("Confirmation Required"),
                        body: String::from("Do you want to proceed with this action?"),
                        ok_label: String::from("Confirm"),
                    });
                }
                "input" => {
                    ui::request_dialog(ui::dialog::DialogRequest::Input {
                        tag: String::from("shell_input"),
                        tone: ui::dialog::DialogTone::Question,
                        title: String::from("Text Input"),
                        prompt: String::from("Enter text:"),
                        initial: String::new(),
                        password: false,
                        ok_label: String::from("Submit"),
                    });
                }
                "open" | "file" => {
                    ui::request_dialog(ui::dialog::DialogRequest::File {
                        tag: String::from("shell_open"),
                        mode: ui::dialog::FileDialogMode::Open,
                        title: String::from("Open File (VFS)"),
                        initial_dir: current_dir(),
                        initial_name: String::new(),
                    });
                }
                "save" => {
                    ui::request_dialog(ui::dialog::DialogRequest::File {
                        tag: String::from("shell_save"),
                        mode: ui::dialog::FileDialogMode::SaveAs,
                        title: String::from("Save As (VFS)"),
                        initial_dir: String::from("/Artan/Users"),
                        initial_name: String::from("belge.txt"),
                    });
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: dialog <info | confirm | input | open | save>"
                    );
                }
            }
        }
        "ws" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                None | Some("status") => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Active Virtual Workspace: {} / 4 (Shortcuts: Super+1..4 or Alt+1..4)",
                        ui::active_workspace_index() + 1
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "Usage: ws <1..4 | move <1..4>>");
                }
                Some("move") => {
                    if let Some(n) = parts.next().and_then(|s| s.parse::<u8>().ok()) {
                        if (1..=4).contains(&n) {
                            ui::request_move_focused_workspace(n - 1);
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Moved focused window to Workspace {}.",
                                n
                            );
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Workspace must be 1..4.");
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: ws move <1..4>");
                    }
                }
                Some(arg) => {
                    if let Ok(n) = arg.parse::<u8>() {
                        if (1..=4).contains(&n) {
                            ui::request_switch_workspace(n - 1);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Switched to Workspace {}.", n);
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Workspace must be 1..4.");
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: ws <1..4 | move <1..4>>");
                    }
                }
            }
        }
        "snap" => {
            use crate::ui::window::SnapZone;
            use crate::ui::PendingSnapCmd;
            let cmd = match rest.trim() {
                s if s.eq_ignore_ascii_case("left") => Some(PendingSnapCmd::Zone(SnapZone::LeftHalf)),
                s if s.eq_ignore_ascii_case("right") => Some(PendingSnapCmd::Zone(SnapZone::RightHalf)),
                s if s.eq_ignore_ascii_case("wide") || s.eq_ignore_ascii_case("leftwide") => {
                    Some(PendingSnapCmd::Zone(SnapZone::LeftWide))
                }
                s if s.eq_ignore_ascii_case("narrow") || s.eq_ignore_ascii_case("rightnarrow") => {
                    Some(PendingSnapCmd::Zone(SnapZone::RightNarrow))
                }
                s if s.eq_ignore_ascii_case("tl") || s.eq_ignore_ascii_case("topleft") => {
                    Some(PendingSnapCmd::Zone(SnapZone::TopLeft))
                }
                s if s.eq_ignore_ascii_case("tr") || s.eq_ignore_ascii_case("topright") => {
                    Some(PendingSnapCmd::Zone(SnapZone::TopRight))
                }
                s if s.eq_ignore_ascii_case("bl") || s.eq_ignore_ascii_case("bottomleft") => {
                    Some(PendingSnapCmd::Zone(SnapZone::BottomLeft))
                }
                s if s.eq_ignore_ascii_case("br") || s.eq_ignore_ascii_case("bottomright") => {
                    Some(PendingSnapCmd::Zone(SnapZone::BottomRight))
                }
                s if s.eq_ignore_ascii_case("max") || s.eq_ignore_ascii_case("maximize") => {
                    Some(PendingSnapCmd::Zone(SnapZone::Maximized))
                }
                s if s.eq_ignore_ascii_case("restore") || s.eq_ignore_ascii_case("normal") => {
                    Some(PendingSnapCmd::Restore)
                }
                s if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("pin") => {
                    Some(PendingSnapCmd::TogglePin)
                }
                _ => None,
            };
            if let Some(c) = cmd {
                ui::request_snap_cmd(c);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Applied window snap '{}' to focused window.", rest.trim());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: snap <left|right|tl|tr|bl|br|max|restore|pin>"
                );
            }
        }
        "clip" => {
            if rest.is_empty() || rest.eq_ignore_ascii_case("get") {
                let (data, mime, rev) = ui::ipc::clipboard_get();
                let mime_name = if mime == artan_shared::clipboard_mime::FILE_PATHS {
                    "file-paths"
                } else {
                    "text/utf8"
                };
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "System Clipboard (rev={}, mime={}, {} bytes):",
                    rev,
                    mime_name,
                    data.len()
                );
                sink.set_color(text_primary);
                if data.is_empty() {
                    let _ = writeln!(SinkWriter(sink), "  (empty)");
                } else {
                    let _ = writeln!(SinkWriter(sink), "  {}", data);
                }
            } else if rest.eq_ignore_ascii_case("clear") {
                ui::ipc::clipboard_clear();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Clipboard cleared.");
            } else if let Some(val) = rest.strip_prefix("set ") {
                ui::ipc::clipboard_set(val, artan_shared::clipboard_mime::TEXT_UTF8);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Copied {} bytes to clipboard.", val.len());
            } else {
                ui::ipc::clipboard_set(rest, artan_shared::clipboard_mime::TEXT_UTF8);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Copied {} bytes to clipboard.", rest.len());
            }
        }
        "perf" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                Some("dirty") => match parts.next() {
                    Some(v) if v.eq_ignore_ascii_case("on") => {
                        ui::compositor::set_dirty_rect_enabled(true);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Dirty-rect partial blitting: ON");
                    }
                    Some(v) if v.eq_ignore_ascii_case("off") => {
                        ui::compositor::set_dirty_rect_enabled(false);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Dirty-rect partial blitting: OFF (full diff)");
                    }
                    _ => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: perf dirty <on|off>");
                    }
                },
                _ => {
                    let st = ui::compositor::stats();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Compositor Perf (Phase 16D): dirty_rect={}, fps={}, total_frames={}, partial_frames={}, cursor_frames={}",
                        st.dirty_rect_enabled,
                        st.fps,
                        st.total_frames,
                        st.dirty_frames,
                        st.cursor_frames
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  last_blitted_pixels={}, last_dirty_rects={}  (Usage: perf dirty <on|off>)",
                        st.last_pixels_blitted,
                        st.last_dirty_rects
                    );
                }
            }
        }
        "anim" => {
            if rest.is_empty() || rest.eq_ignore_ascii_case("status") {
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Animation Engine: enabled={}, speed={}% (Curves: SpringOut, CubicOut, CubicIn, SmoothStep)",
                    ui::animation::is_enabled(),
                    ui::animation::speed_percent()
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: anim <on | off | slow | normal | fast>"
                );
            } else if rest.eq_ignore_ascii_case("on") {
                ui::animation::set_enabled(true);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animations enabled.");
            } else if rest.eq_ignore_ascii_case("off") {
                ui::animation::set_enabled(false);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animations disabled (instant snap).");
            } else if rest.eq_ignore_ascii_case("slow") {
                ui::animation::set_enabled(true);
                ui::animation::set_speed_percent(55);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animation speed -> 55% (cinematic slow-motion).");
            } else if rest.eq_ignore_ascii_case("normal") {
                ui::animation::set_enabled(true);
                ui::animation::set_speed_percent(100);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animation speed -> 100% (default).");
            } else if rest.eq_ignore_ascii_case("fast") {
                ui::animation::set_enabled(true);
                ui::animation::set_speed_percent(175);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animation speed -> 175% (snappy).");
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown anim option '{}'. Try: on, off, slow, normal, fast",
                    rest
                );
            }
        }
        "wm" | "windows" => {
            let snap = ui::window_snapshot_lines();
            let focus = ui::focus_summary();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Open Windows ({} active, panel={}, focus={}):",
                snap.len(),
                ui::panel::current_mode().as_cfg_str(),
                focus
            );
            sink.set_color(text_primary);
            for line in &snap {
                let _ = writeln!(SinkWriter(sink), "{}", line);
                serial_println!("[WM] {}", line);
            }
        }
        "imginfo" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: imginfo <path>  (PNG, JPEG, GIF, WebP, BMP, ICO, TGA, PNM)"
                );
                return Some(None);
            }
            let target = resolve_path(rest);
            let t0 = timer::ticks();
            match fs::read_file(&target) {
                Ok(bytes) => {
                    let detected = crate::image::ImageFormat::detect(&bytes);
                    let res = match detected {
                        Some(crate::image::ImageFormat::Gif | crate::image::ImageFormat::WebP) => {
                            crate::image::AnimatedImage::decode(&bytes).and_then(|anim| {
                                let frames = anim.frames.len();
                                let dur = anim.total_duration_ms();
                                let loops = anim.loop_count;
                                let is_anim = anim.is_animated();
                                let aw = anim.width;
                                let ah = anim.height;
                                let afmt = anim.format;
                                let mut first = anim
                                    .frames
                                    .into_iter()
                                    .next()
                                    .ok_or("Empty animated image")?
                                    .image;
                                first.orig_width = aw;
                                first.orig_height = ah;
                                first.format = afmt;
                                Ok((first, frames, dur, loops, is_anim))
                            })
                        }
                        _ => crate::image::ImageBuffer::decode_bounded(&bytes, 320, 180)
                            .map(|img| (img, 1usize, 0u32, 0u16, false)),
                    };
                    match res {
                        Ok((img, frames, dur_ms, loops, is_anim)) => {
                            let dt_ms = timer::ticks().saturating_sub(t0) * 10;
                            let sample_px = img.pixels.first().copied().unwrap_or(0);
                            let mid_px = img
                                .pixels
                                .get((img.height as usize / 2) * (img.width as usize) + (img.width as usize / 2))
                                .copied()
                                .unwrap_or(0);
                            sink.set_color(ok_green);
                            if is_anim {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{}: {} {}x{} (alpha={}, frames={}, duration={}ms, loops={}, decoded in {}ms)",
                                    target,
                                    img.format.as_str(),
                                    img.orig_width,
                                    img.orig_height,
                                    img.has_alpha,
                                    frames,
                                    dur_ms,
                                    loops,
                                    dt_ms
                                );
                            } else {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{}: {} {}x{} (alpha={}, decoded in {}ms)",
                                    target,
                                    img.format.as_str(),
                                    img.orig_width,
                                    img.orig_height,
                                    img.has_alpha,
                                    dt_ms
                                );
                            }
                            serial_println!(
                                "[IMGINFO] {} -> {} {}x{} alpha={} frames={} dur={}ms p0=0x{:08x} pmid=0x{:08x} ({}ms)",
                                target,
                                img.format.as_str(),
                                img.orig_width,
                                img.orig_height,
                                img.has_alpha,
                                frames,
                                dur_ms,
                                sample_px,
                                mid_px,
                                dt_ms
                            );
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "imginfo error ({}): {}", target, err);
                            serial_println!("[IMGINFO] ERROR {}: {}", target, err);
                        }
                    }
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "imginfo error ({}): {}", target, err);
                    serial_println!("[IMGINFO] ERROR {}: {}", target, err);
                }
            }
        }
        "fx" => {
            if rest.is_empty() {
                let c = ui::effects::config();
                let ps = ui::effects::is_power_saver_active();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Artan UI FX (PowerSaver={}):\n  Panels  : blur={}px  alpha={}\n  Windows : blur={}px  alpha={}\n  Launcher: blur={}px  alpha={}\n  Shadow  : {}px  |  Radius: {}px",
                    if ps { "ON (override)" } else { "off" },
                    c.panel_blur, c.panel_alpha,
                    c.window_blur, c.window_alpha,
                    c.launcher_blur, c.launcher_alpha,
                    c.shadow_spread, c.corner_radius
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Set: fx panel|window|launcher blur <0..16> | alpha <96..255> | fx shadow <0..16> | fx reset | fx wp [path]"
                );
                return Some(None);
            }
            let (sub, val_str) = match rest.find(' ') {
                Some(idx) => (&rest[..idx], rest[idx + 1..].trim()),
                None => (rest, ""),
            };
            match sub {
                "panel" | "window" | "launcher" => {
                    let mut it = val_str.split_whitespace();
                    let prop = it.next().unwrap_or("");
                    let num = it.next().unwrap_or("");
                    match (prop, num.parse::<u8>()) {
                        ("blur", Ok(v)) => {
                            let c = v.min(16);
                            match sub {
                                "panel" => ui::effects::set_panel_blur(c),
                                "window" => ui::effects::set_window_blur(c),
                                _ => {
                                    ui::effects::set_launcher_blur(c);
                                    ui::ipc::refresh_shared_fx();
                                }
                            }
                            ui::request_save_effects();
                            ui::request_redraw();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "{} blur -> {}px", sub, c);
                        }
                        ("alpha" | "opacity", Ok(v)) => {
                            let c = v.clamp(96, 255);
                            match sub {
                                "panel" => ui::effects::set_panel_alpha(c),
                                "window" => ui::effects::set_window_alpha(c),
                                _ => {
                                    ui::effects::set_launcher_alpha(c);
                                    ui::ipc::refresh_shared_fx();
                                }
                            }
                            ui::request_save_effects();
                            ui::request_redraw();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "{} opacity -> {}/255", sub, c);
                        }
                        _ => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: fx {} blur <0..16> | fx {} alpha <96..255>",
                                sub, sub
                            );
                        }
                    }
                }
                "blur" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_blur_radius(v);
                        ui::ipc::refresh_shared_fx();
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Frosted blur radius -> {}px", v.min(16));
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx blur <0..16>");
                    }
                },
                "alpha" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_window_alpha(v);
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Window translucency alpha -> {}",
                            v.clamp(96, 255)
                        );
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx alpha <96..255>");
                    }
                },
                "shadow" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_shadow_spread(v);
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Ambient shadow spread -> {}px", v.min(16));
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx shadow <0..16>");
                    }
                },
                "radius" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_corner_radius(v);
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Window corner radius -> {}px", v.min(16));
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx radius <0..16>");
                    }
                },
                "reset" => {
                    ui::effects::reset_defaults();
                    ui::ipc::refresh_shared_fx();
                    ui::request_save_effects();
                    ui::request_redraw();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Restored default Artan UI FX settings.");
                }
                "wp" => {
                    if val_str.eq_ignore_ascii_case("default")
                        || val_str.eq_ignore_ascii_case("procedural")
                    {
                        ui::request_wallpaper_change(None);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Restored procedural Artan UI backdrop.");
                    } else {
                        let wp = if val_str.is_empty() {
                            String::from("/System/ui/Wallpapers/wallpaper_06.jpg")
                        } else {
                            resolve_path(val_str)
                        };
                        match fs::read_file(&wp) {
                            Ok(bytes) if crate::image::ImageFormat::detect(&bytes).is_some() => {
                                ui::request_wallpaper_change(Some(&wp));
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Wallpaper updated: {}", wp);
                            }
                            Ok(_) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Unsupported image format: {}", wp);
                            }
                            Err(_) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Wallpaper file not found: {}", wp);
                            }
                        }
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown fx option '{}'. Try: panel, window, launcher, blur, alpha, shadow, radius, reset, wp",
                        sub
                    );
                }
            }
        }
        "wallpaper" | "wp" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                let cur = ui::pending_wallpaper_override()
                    .unwrap_or_else(|| ui::theme::DesktopConfig::load().wallpaper_path)
                    .unwrap_or_else(|| String::from("procedural"));
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Wallpaper: {} (Usage: wallpaper <default | path>)",
                    cur
                );
            } else {
                let target = trimmed
                    .strip_prefix("set ")
                    .unwrap_or(trimmed)
                    .trim()
                    .trim_matches('"');
                if target.eq_ignore_ascii_case("default")
                    || target.eq_ignore_ascii_case("procedural")
                    || target.eq_ignore_ascii_case("reset")
                {
                    ui::request_wallpaper_change(None);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Restored procedural Artan UI backdrop.");
                } else {
                    let wp = resolve_path(target);
                    match fs::read_file(&wp) {
                        Ok(bytes) if crate::image::ImageFormat::detect(&bytes).is_some() => {
                            ui::request_wallpaper_change(Some(&wp));
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Wallpaper updated: {}", wp);
                        }
                        Ok(_) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Unsupported image format: {}", wp);
                        }
                        Err(_) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Wallpaper file not found: {}", wp);
                        }
                    }
                }
            }
        }
        "mouse" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mouse: speed={}% | primary={} | natural_scroll={} | wheel={} | packets={}",
                        crate::drivers::mouse::sensitivity_percent(),
                        if crate::drivers::mouse::left_handed() { "Right" } else { "Left" },
                        crate::drivers::mouse::natural_scroll(),
                        crate::drivers::mouse::has_scroll_wheel(),
                        crate::drivers::mouse::packet_count()
                    );
                }
                Some("speed") | Some("sensitivity") => {
                    if let Some(v) = it.next().and_then(|s| s.parse::<u16>().ok()) {
                        crate::drivers::mouse::set_sensitivity_percent(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Pointer speed: {}%",
                            crate::drivers::mouse::sensitivity_percent()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: mouse speed <50..200>");
                    }
                }
                Some("button") | Some("primary") => {
                    let side = it.next().unwrap_or("");
                    if side.eq_ignore_ascii_case("right") {
                        crate::drivers::mouse::set_left_handed(true);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Primary mouse button: Right (Left-Handed)");
                    } else if side.eq_ignore_ascii_case("left") {
                        crate::drivers::mouse::set_left_handed(false);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Primary mouse button: Left (Standard)");
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: mouse button <left|right>");
                    }
                }
                Some("natural") => {
                    let cur = crate::drivers::mouse::natural_scroll();
                    let next = match it.next() {
                        Some(v) => crate::constants::parse_bool_flag(v).unwrap_or(!cur),
                        None => !cur,
                    };
                    crate::drivers::mouse::set_natural_scroll(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Natural scrolling: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown mouse option '{}'. Usage: mouse [speed <50..200> | button <left|right> | natural <on|off>]",
                        other
                    );
                }
            }
        }
        "desktop" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                Some("iconsize") | Some("icon_size") => {
                    let sz = it.next().unwrap_or("medium").to_ascii_lowercase();
                    let canon = if sz == "small" || sz == "0" {
                        "small"
                    } else if sz == "large" || sz == "2" {
                        "large"
                    } else {
                        "medium"
                    };
                    let home = crate::security::active_user().home_dir;
                    let data_dir = alloc::format!("{}/Data", home);
                    let _ = fs::create_dir(&data_dir);
                    let cfg_path = alloc::format!("{}/desktop_icon_size.cfg", data_dir);
                    let _ = fs::write_file(&cfg_path, canon.as_bytes());
                    crate::ui::shell_svc::bump_user_gen();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Desktop icon size: {}", canon);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: desktop iconsize <small|medium|large>");
                }
            }
        }
        "font" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None | Some("list") => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Active Font: {} (id={}, size={}, ttf={})",
                        crate::font::active_font_name(),
                        crate::font::active_font_id(),
                        crate::font::active_font_size().label(),
                        crate::font::is_ttf_active()
                    );
                    sink.set_color(text_primary);
                    let cur_id = crate::font::active_font_id();
                    for d in crate::font::list_font_catalog() {
                        let mark = if d.id == cur_id { "*" } else { " " };
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  {} {:<20} -> {}",
                            mark,
                            d.id,
                            d.display_name
                        );
                    }
                    let _ = writeln!(
                        SinkWriter(sink),
                        "UTF-8 Sample: Çç Ğğ İı Öö Şş Üü • ₺ € ° ✓"
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: font [list | next | prev | set <artan|artan-light|artan-medium|artan-semibold|artan-bold|arial|times|tahoma|courier> | size <small|medium|large|xlarge>]"
                    );
                }
                Some("next") => {
                    let name = crate::font::cycle_font(1);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Active font switched: {}", name);
                }
                Some("prev") => {
                    let name = crate::font::cycle_font(-1);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Active font switched: {}", name);
                }
                Some("size") => {
                    let target = it.next().unwrap_or("");
                    if target.is_empty() {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Active Font Size: {} (options: small, medium, large, xlarge)",
                            crate::font::active_font_size().label()
                        );
                    } else if let Some(sz) = crate::font::FontSize::from_str(target) {
                        crate::font::set_font_size(sz);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "System font size updated: {}", sz.label());
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Unknown font size '{}'. Use: small | medium | large | xlarge",
                            target
                        );
                    }
                }
                Some("set") => {
                    let target = it.next().unwrap_or("");
                    match crate::font::set_font_by_name(target) {
                        Ok(name) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Font updated: {} (Çç Ğğ İı Öö Şş Üü)",
                                name
                            );
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "{}: '{}'. Example: font set artan | artan-light | artan-semibold | artan-bold | arial",
                                err,
                                target
                            );
                        }
                    }
                }
                Some(other) => match crate::font::set_font_by_name(other) {
                    Ok(name) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Active font: {}", name);
                    }
                    Err(err) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "{}. Usage: font [list | next | prev | set <arial|times|tahoma|courier|sans|mono|bold>]",
                            err
                        );
                    }
                },
            }
        }
        "kbd" => {
            if rest.is_empty() {
                let cur = crate::drivers::keyboard::layout();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Keyboard Layout: {} ({}) | Options: trq, trf, us (switch with Alt+Shift)",
                    cur.display_name(),
                    cur.slug()
                );
            } else if let Some(lay) = crate::drivers::keyboard::KeyboardLayout::from_str(rest) {
                crate::drivers::keyboard::set_layout(lay);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Keyboard layout set to: {}", lay.display_name());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: kbd <trq|trf|us>");
            }
        }
        "lang" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                let code = crate::i18n::active_code();
                let name = crate::i18n::active_name();
                let keys = crate::i18n::active_key_count();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Locale: {} ({}) [{} .artloc keys] -> {}",
                    name,
                    code,
                    keys,
                    crate::i18n::tr("common.welcome", "Welcome to Artan OS!")
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: lang <list|next|set <code>|tr <key>|en-US|tr-TR>"
                );
            } else if trimmed.eq_ignore_ascii_case("list") {
                let cur = crate::i18n::active_code();
                sink.set_color(dir_cyan);
                let _ = writeln!(SinkWriter(sink), "Installed .artloc Language Packs (/System/Languages):");
                for d in crate::i18n::available_locales() {
                    let active = if artan_shared::artloc::locale_eq(&d.code, &cur) {
                        "*"
                    } else {
                        " "
                    };
                    sink.set_color(if active == "*" { ok_green } else { text_primary });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  [{}] {:<8} {} ({})",
                        active,
                        d.code,
                        d.name,
                        d.english_name
                    );
                }
            } else if trimmed.eq_ignore_ascii_case("next") {
                let d = crate::i18n::cycle_locale();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Language switched: {} ({}) -> {}",
                    d.name,
                    d.code,
                    crate::i18n::tr("common.welcome", "Welcome to Artan OS!")
                );
            } else if let Some(key_q) = trimmed.strip_prefix("tr ").or_else(|| trimmed.strip_prefix("get ")) {
                let k = key_q.trim();
                match crate::i18n::tr_opt(k) {
                    Some(v) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{} = {}", k, v);
                    }
                    None => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Key '{}' not found in active .artloc catalog.", k);
                    }
                }
            } else {
                let target = trimmed.strip_prefix("set ").unwrap_or(trimmed).trim();
                match crate::i18n::set_locale(target) {
                    Ok(d) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Language switched: {} ({}) -> {}",
                            d.name,
                            d.code,
                            crate::i18n::tr("common.welcome", "Welcome to Artan OS!")
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Error: {} (run 'lang list')", e);
                    }
                }
            }
        }
        "bootscreen" => {
            let trimmed = rest.trim();
            let (sub, arg) = match trimmed.split_once(' ') {
                Some((a, b)) => (a.trim().to_ascii_lowercase(), b.trim()),
                None => (trimmed.to_ascii_lowercase(), ""),
            };
            match sub.as_str() {
                "" | "preview" | "boot" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Boot Animation & Welcome preview...");
                    crate::ui::request_bootscreen_preview(1);
                }
                "update" | "preview-update" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live System Update screen preview...");
                    crate::ui::request_bootscreen_preview(2);
                }
                "welcome" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Welcome screen preview...");
                    crate::ui::request_bootscreen_preview(3);
                }
                "shutdown" | "kapat" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Shutting down screen preview...");
                    crate::ui::request_bootscreen_preview(4);
                }
                "reboot" | "restart" | "yenidenbaslat" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Restarting screen preview...");
                    crate::ui::request_bootscreen_preview(5);
                }
                "live" | "install" | "try" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Launching interactive Live / Uninstalled (Install / Try) screen preview..."
                    );
                    crate::ui::request_bootscreen_preview(6);
                }
                "os-selector" | "selector" | "bootmenu" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Launching interactive Artan OS Operating System Selector preview..."
                    );
                    crate::ui::request_bootscreen_preview(7);
                }
                "status" => {
                    let flags = crate::ui::live_welcome::boot_flags();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Artan OS Boot & Installation State:");
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Installed on Storage : {}",
                        crate::ui::live_welcome::is_system_installed()
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  USB / Removable Boot : {}",
                        crate::ui::live_welcome::is_usb_boot()
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Live ISO Session     : {}",
                        crate::ui::live_welcome::is_live_iso_boot()
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Other OSes Detected  : {}",
                        crate::ui::live_welcome::other_os_count()
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  UEFI OS Selector Ran : {} (flags=0x{:X})",
                        (flags & artan_shared::boot_flags::BOOT_MENU_SHOWN) != 0,
                        flags
                    );
                }
                "stage-update" | "update-once" => {
                    let ver = if arg.is_empty() { "1.1.0" } else { arg };
                    match crate::ui::boot_splash::schedule_pending_update(
                        ver,
                        "Artan OS Core, Artan UI & .artloc System Update",
                    ) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Staged offline System Update v{} in /Data/System/pending_update.cfg (will run on next boot).",
                                ver
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                        }
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: bootscreen <preview|update|welcome|shutdown|reboot|live|os-selector|status|stage-update [ver]>"
                    );
                }
            }
        }
        "datefmt" => {
            if rest.is_empty() {
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "{} | date={} time={} seconds={} (Usage: datefmt <dmy|ymd|mdy|24h|12h|seconds <on|off>>)",
                    rtc::format_panel_clock(rtc::now_local()),
                    rtc::date_format().slug(),
                    rtc::time_format().slug(),
                    rtc::show_seconds()
                );
            } else if let Some(arg) = rest
                .strip_prefix("seconds ")
                .or_else(|| rest.strip_prefix("sec "))
            {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    rtc::set_show_seconds(en);
                    let state_lbl = if en {
                        crate::i18n::tr("common.on", "On")
                    } else {
                        crate::i18n::tr("common.off", "Off")
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.region.status_seconds",
                        "Show seconds: {val}",
                        &[("val", &state_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: datefmt seconds <on|off>");
                }
            } else if let Some(df) = rtc::DateFormat::from_str(rest) {
                rtc::set_date_format(df);
                let val = rtc::format_date(rtc::now_local());
                let msg = crate::i18n::tr_fmt(
                    "settings.region.status_date_fmt",
                    "Date format: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if let Some(tf) = rtc::TimeFormat::from_str(rest) {
                rtc::set_time_format(tf);
                let val = rtc::format_time(rtc::now_local());
                let msg = crate::i18n::tr_fmt(
                    "settings.region.status_time_fmt",
                    "Clock format: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: datefmt <dmy|ymd|mdy|24h|12h|seconds <on|off>>"
                );
            }
        }
        "audio" | "vol" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::audio::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Audio  : {} | Volume: {}% | Muted: {} | Output: {} (Mode={}, HP={})",
                        s.controller_name,
                        s.volume,
                        s.muted,
                        if s.active_output_is_hp { "Headphones" } else { "Speakers" },
                        s.output_mode.as_str(),
                        if s.hp_plugged { "Plugged" } else { "Unplugged" }
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Backend: {} | DMA={} | Codecs=0x{:04x} (DAC=0x{:02x}, ADC=0x{:02x}, Pin=0x{:02x}) | Frames={}",
                        s.backend.label(),
                        s.dma_ready,
                        s.codec_mask,
                        s.dac_nid,
                        s.adc_nid,
                        s.pin_nid,
                        s.pcm_frames_played
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mic    : {} | Vol: {}% | Muted: {} | Recording: {} | DMA={}",
                        if s.mic_present { "Detected" } else { "Software" },
                        s.mic_volume,
                        s.mic_muted,
                        s.mic_recording,
                        s.mic_dma_ready
                    );
                }
                Some("output") | Some("out") => {
                    if let Some(m) = it.next() {
                        let mode = crate::drivers::audio::AudioOutputMode::from_str(m);
                        crate::drivers::audio::set_output_mode(mode);
                        let s = crate::drivers::audio::snapshot();
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Audio output mode: {} (active: {})",
                            s.output_mode.as_str(),
                            if s.active_output_is_hp { "Headphones" } else { "Speakers" }
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio output <auto|speakers|headphones>");
                    }
                }
                Some("mic") => {
                    match it.next() {
                        Some("on") | Some("unmute") => {
                            crate::drivers::audio::set_mic_muted(false);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone enabled (unmuted).");
                        }
                        Some("off") | Some("mute") => {
                            crate::drivers::audio::set_mic_muted(true);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone muted.");
                        }
                        Some("vol") | Some("volume") => {
                            if let Some(v) = it.next().and_then(|s| s.parse::<u8>().ok()) {
                                crate::drivers::audio::set_mic_volume(v);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Microphone gain: {}%",
                                    crate::drivers::audio::mic_volume()
                                );
                            } else {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Usage: audio mic vol <0..100>");
                            }
                        }
                        Some("rec") | Some("start") => {
                            crate::drivers::audio::start_mic_recording();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone recording started (16kHz mono).");
                        }
                        Some("stop") => {
                            crate::drivers::audio::stop_mic_recording();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone recording stopped.");
                        }
                        Some("save") => {
                            let target = it.next().map(resolve_path);
                            match crate::drivers::audio::save_mic_recording_wav(target.as_deref()) {
                                Ok((p, sz)) => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(SinkWriter(sink), "Saved WAV: {} ({} bytes)", p, sz);
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "Mic save failed: {}", e);
                                }
                            }
                        }
                        _ => {
                            let s = crate::drivers::audio::snapshot();
                            sink.set_color(text_primary);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Mic: present={} muted={} vol={}% rec={} peak={}%",
                                s.mic_present, s.mic_muted, s.mic_volume, s.mic_recording, s.mic_peak_level
                            );
                        }
                    }
                }
                Some("mixer") => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Active Audio Mixer Channels:");
                    sink.set_color(text_primary);
                    for (id, name, vol, muted, active) in crate::drivers::audio::mixer_snapshot() {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {:<20} vol={}% muted={} active={}",
                            id, name, vol, muted, active
                        );
                    }
                }
                Some("appvol") => {
                    let id = it.next().and_then(|s| s.parse::<u32>().ok());
                    let val = it.next();
                    if let (Some(id), Some(v)) = (id, val) {
                        if v.eq_ignore_ascii_case("mute") {
                            let _ = crate::drivers::audio::toggle_channel_muted(id);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Toggled mute on mixer channel {}.", id);
                        } else if let Ok(pct) = v.parse::<u8>() {
                            let _ = crate::drivers::audio::set_channel_volume(id, pct);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Mixer channel {} volume set to {}%.", id, pct.min(100));
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio appvol <id> <0..100|mute>");
                    }
                }
                Some("mute") => {
                    let cur = crate::drivers::audio::is_muted();
                    let next = match it.next() {
                        Some(arg) => crate::constants::parse_bool_flag(arg).unwrap_or(!cur),
                        None => !cur,
                    };
                    crate::drivers::audio::set_muted(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Audio muted: {}",
                        crate::drivers::audio::is_muted()
                    );
                }
                Some("volume") | Some("vol") => {
                    if let Some(v) = it.next().and_then(|s| s.parse::<u8>().ok()) {
                        crate::drivers::audio::set_volume(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Audio volume: {}%",
                            crate::drivers::audio::volume()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio volume <0..100>");
                    }
                }
                Some("beep") | Some("chime") => {
                    crate::drivers::audio::play_chime();
                    let s = crate::drivers::audio::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Played Artan chime via {} (total PCM frames: {}).",
                        s.backend.label(),
                        s.pcm_frames_played
                    );
                }
                Some("tone") => {
                    let hz = it.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(440);
                    let ms = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(150);
                    crate::drivers::audio::play_tone(hz, ms);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Played {} Hz tone for {} ms.", hz, ms);
                }
                Some("info") | Some("probe") => {
                    if let Some(p) = it.next() {
                        let resolved = resolve_path(p);
                        match crate::audio::probe_audio_vfs(&resolved) {
                            Ok(info) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{} ({}) | {} Hz {}ch {}-bit | {} kbps | {}.{:03}s | Playable={}",
                                    info.format.as_str(),
                                    info.codec,
                                    info.sample_rate,
                                    info.channels,
                                    info.bits_per_sample,
                                    info.bitrate_kbps,
                                    info.duration_ms / 1000,
                                    info.duration_ms % 1000,
                                    info.playable
                                );
                                if !info.title.is_empty() || !info.artist.is_empty() || !info.album.is_empty() {
                                    sink.set_color(dir_cyan);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  Tags: Title='{}' | Artist='{}' | Album='{}'",
                                        info.title, info.artist, info.album
                                    );
                                }
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Audio probe failed '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio info <path>");
                    }
                }
                Some("formats") => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Playable : .wav (PCM 8/16/24/32, Float32, A-Law, u-Law, IMA ADPCM), .flac (Lossless), .aiff/.aif, .au/.snd, .artau, .ogg (Ogg-FLAC)"
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Metadata : .mp3/.mp2 (ID3v2/v1 + Xing/VBRI), .ogg/.oga (Vorbis + Comments), .opus (OpusHead/Tags), .m4a (ISO BMFF), .aac (ADTS)"
                    );
                }
                Some("play") => {
                    if let Some(p) = it.next() {
                        let resolved = resolve_path(p);
                        match crate::audio::play_audio_vfs(&resolved) {
                            Ok((info, frames)) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Played '{}' [{} / {} | {} Hz {}ch] -> {} PCM frames @ 48 kHz.",
                                    resolved,
                                    info.format.as_str(),
                                    info.codec,
                                    info.sample_rate,
                                    info.channels,
                                    frames
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Cannot play '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio play <path.wav|.flac|.aiff|.au|.artau>");
                    }
                }
                Some(num) => {
                    if let Ok(v) = num.parse::<u8>() {
                        crate::drivers::audio::set_volume(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Audio volume: {}%",
                            crate::drivers::audio::volume()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: audio [0..100 | mute | chime | tone <hz> <ms> | info <file> | play <file> | formats]"
                        );
                    }
                }
            }
        }
        "display" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::display::snapshot();
                    let (nw, nh) = crate::drivers::display::native_mode();
                    let topo = crate::drivers::display::topology();
                    let ((x1, y1), (x2, y2)) = topo.monitor_positions(s.width);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Display: {} | {}x{} @{}Hz ({}) | Brightness: {}% | Night Light: {}",
                        s.monitor_name,
                        s.width,
                        s.height,
                        s.refresh_hz,
                        s.pixel_format,
                        s.brightness,
                        s.night_light
                    );
                    sink.set_color(text_primary);
                    let mut modes_str = alloc::string::String::new();
                    for (idx, (mw, mh)) in crate::drivers::display::detected_modes().iter().enumerate() {
                        if idx > 0 {
                            modes_str.push_str(", ");
                        }
                        let _ = write!(modes_str, "{}x{}", mw, mh);
                    }
                    let (lw, lh) = crate::drivers::display::logical_dimensions(s.width, s.height);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Native: {}x{} | Scale: {}% ({}x{} logical) | Backend: {} | Runtime Modeset: {} | Modes: {}",
                        nw,
                        nh,
                        s.scale_pct,
                        lw,
                        lh,
                        s.modeset_backend,
                        if s.supports_modeset { "Supported" } else { "Fixed GOP" },
                        modes_str
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Topology: layout={} primary={} second={} side={} offy={} mon1={}x{}@{},{} mon2={}x{}@{},{}",
                        topo.layout.as_str(),
                        topo.primary_idx,
                        if topo.secondary_connected { "on" } else { "off" },
                        if topo.secondary_on_left { "left" } else { "right" },
                        topo.secondary_offset_y,
                        s.width,
                        s.height,
                        x1,
                        y1,
                        topo.mon2_w,
                        topo.mon2_h,
                        x2,
                        y2
                    );
                }
                Some("auto") | Some("detect") => {
                    let (nw, nh) = crate::drivers::display::native_mode();
                    if crate::drivers::display::supports_modesetting() {
                        crate::ui::request_display_mode(nw, nh);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Detected monitor native mode {}x{} — applying...",
                            nw, nh
                        );
                    } else {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Detected monitor native GOP mode {}x{}.",
                            nw, nh
                        );
                    }
                }
                Some("layout") => {
                    if let Some(m) = it.next().and_then(crate::drivers::display::DisplayLayoutMode::from_str) {
                        crate::drivers::display::set_layout_mode(m);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Display layout: {}", m.as_str());
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: display layout <single|extend|mirror>");
                    }
                }
                Some("second") | Some("monitor2") => {
                    let cur = crate::drivers::display::topology().secondary_connected;
                    let next = match it.next() {
                        Some("on") | Some("add") | Some("true") => true,
                        Some("off") | Some("remove") | Some("false") => false,
                        _ => !cur,
                    };
                    crate::drivers::display::set_secondary_connected(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Secondary monitor: {}",
                        if next { "Connected" } else { "Disconnected" }
                    );
                }
                Some("arrange") => {
                    let side = it.next().unwrap_or("right");
                    let on_left = side.eq_ignore_ascii_case("left");
                    let off_y = it.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                    crate::drivers::display::set_arrangement(on_left, off_y);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Monitor arrangement: Display 2 on {} (offset_y={})",
                        if on_left { "left" } else { "right" },
                        off_y
                    );
                }
                Some("primary") => {
                    let idx = it.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(1);
                    crate::drivers::display::set_primary_monitor(idx);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Primary display: Display {}",
                        crate::drivers::display::topology().primary_idx
                    );
                }
                Some("mode") | Some("res") | Some("resolution") => {
                    if let Some(arg) = it.next() {
                        let parsed = arg
                            .split_once('x')
                            .or_else(|| arg.split_once('X'))
                            .and_then(|(ws, hs)| {
                                Some((ws.parse::<u32>().ok()?, hs.parse::<u32>().ok()?))
                            });
                        if let Some((w, h)) = parsed {
                            if !crate::drivers::display::supports_modesetting() {
                                sink.set_color(warn_amber);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Runtime modesetting unavailable on fixed UEFI GOP adapter."
                                );
                            } else if !(640..=1920).contains(&w)
                                || !(480..=1200).contains(&h)
                                || (w & 1) != 0
                            {
                                sink.set_color(warn_amber);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Unsupported mode {}x{}. Try: 1024x768, 1280x720, 1366x768, 1440x900, 1600x900, 1920x1080",
                                    w, h
                                );
                            } else {
                                crate::ui::request_display_mode(w, h);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Switching display resolution to {}x{}...",
                                    w, h
                                );
                            }
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: display mode <1024x768 | 1280x720 | 1366x768 | 1440x900 | 1600x900 | 1920x1080>"
                            );
                        }
                    } else {
                        sink.set_color(text_primary);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Supported modes: 1024x768, 1280x720, 1366x768, 1440x900, 1600x900, 1920x1080"
                        );
                    }
                }
                Some("scale") | Some("dpi") => {
                    if let Some(arg) = it.next() {
                        if let Ok(raw) = arg.trim().trim_end_matches('%').parse::<u16>() {
                            let norm = crate::drivers::display::normalize_scale_pct(raw);
                            crate::ui::request_display_scale(norm);
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Display scaling: {}% ({} DPI)",
                                norm,
                                (96u32 * norm as u32) / 100
                            );
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: display scale <100 | 125 | 150 | 175 | 200>"
                            );
                        }
                    } else {
                        let cur = crate::drivers::display::scale_pct();
                        sink.set_color(text_primary);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Display scaling: {}% ({} DPI) — options: 100%, 125%, 150%, 175%, 200%",
                            cur,
                            (96u32 * cur as u32) / 100
                        );
                    }
                }
                Some("brightness") | Some("bright") => {
                    if let Some(v) = it.next().and_then(|s| s.parse::<u8>().ok()) {
                        crate::drivers::display::set_brightness(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Brightness: {}%",
                            crate::drivers::display::brightness()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: display brightness <40..100>");
                    }
                }
                Some("night") => {
                    let next = !crate::drivers::display::night_light();
                    crate::drivers::display::set_night_light(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Night Light: {}", next);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: display [mode <WxH> | scale <100..200> | brightness <40..100> | night]"
                    );
                }
            }
        }
        _ => return None,
    }
    Some(None)
}
