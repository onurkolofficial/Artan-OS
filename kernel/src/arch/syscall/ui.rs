//! # Window, IPC, Localization, Dialog & Input Syscalls (`kernel/src/arch/syscall/ui.rs`)

use alloc::format;
use alloc::string::String;
use core::mem::size_of;

use artan_shared::{
    dialog_kind, dialog_op, shell_op, win_flags, NotifyDesc, RawInputState, SharedGlyphMetrics,
    SharedThemeInfo, ShellOpDesc, ShellRegion, SysDialogDesc, WinCreateDesc, WinEvent,
};

use crate::arch::idt::InterruptFrame;
use crate::memory::vmm;
use crate::serial_println;

use super::{
    require_cap, SYSCALL_ERR, SYS_CLIPBOARD_GET, SYS_CLIPBOARD_SET, SYS_DIALOG, SYS_DND_BEGIN,
    SYS_DND_TAKE_DROP, SYS_GET_GLYPH, SYS_GET_LOCALE, SYS_GET_THEME, SYS_INPUT_POLL,
    SYS_LIST_LOCALES, SYS_NOTIFY, SYS_SHELL_OP, SYS_TRANSLATE, SYS_WIN_CLOSE, SYS_WIN_CREATE,
    SYS_WIN_CTL, SYS_WIN_POLL_EVENT, SYS_WIN_PRESENT, SYS_WIN_PRESENT_RECT, SYS_WIN_SET_TITLE,
};

pub(super) fn handle(f: &mut InterruptFrame) -> bool {
    if !matches!(f.rax, SYS_WIN_CREATE | SYS_WIN_PRESENT | SYS_WIN_PRESENT_RECT | SYS_WIN_POLL_EVENT | SYS_WIN_SET_TITLE | SYS_WIN_CLOSE | SYS_GET_THEME | SYS_GET_GLYPH | SYS_GET_LOCALE | SYS_TRANSLATE | SYS_LIST_LOCALES | SYS_CLIPBOARD_SET | SYS_CLIPBOARD_GET | SYS_DND_BEGIN | SYS_DND_TAKE_DROP | SYS_NOTIFY | SYS_WIN_CTL | SYS_SHELL_OP | SYS_DIALOG | SYS_INPUT_POLL) {
        return false;
    }
    let _uac = crate::arch::UserAccessGuard::new();
    let arg0 = f.rdi;
    let arg1 = f.rsi;
    let arg2 = f.rdx;
    let arg3 = f.r10;

    match f.rax {
        SYS_WIN_CREATE => {
            let need = size_of::<WinCreateDesc>();
            if !vmm::is_user_range_accessible(arg0, need, false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let desc = unsafe { core::ptr::read_unaligned(arg0 as *const WinCreateDesc) };
            let title_len = (desc.title_len as usize).min(128);
            let app_id_len = (desc.app_id_len as usize).min(128);
            if (title_len > 0 && !vmm::is_user_range_accessible(desc.title_ptr, title_len, false))
                || (app_id_len > 0
                    && !vmm::is_user_range_accessible(desc.app_id_ptr, app_id_len, false))
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let title = if title_len > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.title_ptr as *const u8, title_len) };
                String::from(core::str::from_utf8(b).unwrap_or("Artan App"))
            } else {
                String::from("Artan App")
            };
            let app_id = if app_id_len > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.app_id_ptr as *const u8, app_id_len) };
                String::from(core::str::from_utf8(b).unwrap_or("artan.app"))
            } else {
                String::from("artan.app")
            };
            let is_layer = (desc.flags
                & (win_flags::LAYER_BACKGROUND | win_flags::LAYER_PANEL | win_flags::LAYER_OVERLAY))
                != 0;
            if is_layer
                && !require_cap(
                    crate::security::AppCapabilities::SYSTEM_SHELL,
                    "SYS_WIN_CREATE(LAYER)",
                )
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::create_window(
                pid,
                title,
                app_id,
                desc.width,
                desc.height,
                desc.min_width,
                desc.min_height,
                desc.shm_id,
                desc.flags,
            ) {
                Ok(handle) => handle,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_WIN_PRESENT => {
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::present_window(pid, arg0, arg1, arg2 as u32, arg3 as u32) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_WIN_PRESENT_RECT => {
            let pid = crate::task::current_pid();
            let arg4 = f.r8;
            let arg5 = f.r9;
            let dx = (arg4 >> 32) as u32;
            let dy = (arg4 & 0xFFFF_FFFF) as u32;
            let dw = (arg5 >> 32) as u32;
            let dh = (arg5 & 0xFFFF_FFFF) as u32;
            f.rax = match crate::ui::ipc::present_window_rect(
                pid,
                arg0,
                arg1,
                arg2 as u32,
                arg3 as u32,
                dx,
                dy,
                dw,
                dh,
            ) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_WIN_POLL_EVENT => {
            let need = size_of::<WinEvent>();
            if !vmm::is_user_range_accessible(arg1, need, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let pid = crate::task::current_pid();
            match crate::ui::ipc::poll_event(pid, arg0) {
                Ok(Some(ev)) => {
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut WinEvent, ev);
                    }
                    f.rax = 1;
                }
                Ok(None) => {
                    f.rax = 0;
                }
                Err(_) => {
                    f.rax = SYSCALL_ERR;
                }
            }
        }
        SYS_WIN_SET_TITLE => {
            let len = (arg2 as usize).min(128);
            if len > 0 && !vmm::is_user_range_accessible(arg1, len, false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let title = if len > 0 {
                let b = unsafe { core::slice::from_raw_parts(arg1 as *const u8, len) };
                String::from(core::str::from_utf8(b).unwrap_or("Artan App"))
            } else {
                String::from("Artan App")
            };
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::set_title(pid, arg0, title) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_WIN_CLOSE => {
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::close_from_client(pid, arg0) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_GET_THEME => {
            let need = size_of::<SharedThemeInfo>();
            if !vmm::is_user_range_accessible(arg0, need, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let info = crate::ui::ipc::current_shared_theme();
            unsafe {
                core::ptr::write_unaligned(arg0 as *mut SharedThemeInfo, info);
            }
            f.rax = 0;
        }
        SYS_GET_GLYPH => {
            let Some(ch) = char::from_u32(arg0 as u32) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            let px_h = (arg1 as i32).clamp(8, 48);
            let metrics_sz = size_of::<SharedGlyphMetrics>();
            const MAX_ALPHA_BUF: usize = 4096;
            if !vmm::is_user_range_accessible(arg2, metrics_sz, true)
                || (arg3 != 0 && !vmm::is_user_range_accessible(arg3, MAX_ALPHA_BUF, true))
            {
                f.rax = SYSCALL_ERR;
                return true;
            }

            let ttf_written = crate::font::with_ttf_glyph(ch, px_h, |g| {
                let total = (g.width.max(0) as usize).saturating_mul(g.height.max(0) as usize);
                if total <= MAX_ALPHA_BUF && total <= g.alpha.len() {
                    let m = SharedGlyphMetrics {
                        width: g.width,
                        height: g.height,
                        x_off: g.x_off,
                        y_off: g.y_off,
                        advance: g.advance,
                        is_ttf: 1,
                    };
                    unsafe {
                        core::ptr::write_unaligned(arg2 as *mut SharedGlyphMetrics, m);
                        if arg3 != 0 && total > 0 {
                            core::ptr::copy_nonoverlapping(g.alpha.as_ptr(), arg3 as *mut u8, total);
                        }
                    }
                    true
                } else {
                    false
                }
            });

            if ttf_written != Some(true) {
                // Fallback to built-in 8x16 crisp bitmap profile scaled cleanly to `px_h`.
                let scale = (px_h / 16).max(1).min(3);
                let gw = 8 * scale;
                let gh = 16 * scale;
                let glyph = crate::font::glyph_16_for(ch);
                let m = SharedGlyphMetrics {
                    width: gw,
                    height: gh,
                    x_off: 0,
                    y_off: 0,
                    advance: 9 * scale,
                    is_ttf: 0,
                };
                unsafe {
                    core::ptr::write_unaligned(arg2 as *mut SharedGlyphMetrics, m);
                    if arg3 != 0 {
                        let out = core::slice::from_raw_parts_mut(arg3 as *mut u8, (gw * gh) as usize);
                        out.fill(0);
                        for (row, &bits) in glyph.iter().enumerate() {
                            for col in 0..8usize {
                                if ((bits >> (7 - col)) & 1) != 0 {
                                    for sy in 0..(scale as usize) {
                                        let py = row * (scale as usize) + sy;
                                        for sx in 0..(scale as usize) {
                                            let px = col * (scale as usize) + sx;
                                            out[py * (gw as usize) + px] = 255;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            f.rax = 0;
        }
        SYS_GET_LOCALE => {
            let cap = (arg1 as usize).min(64);
            if cap == 0 || !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let code = crate::i18n::active_code();
            let b = code.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
        }
        SYS_TRANSLATE => {
            let key_len = (arg1 as usize).min(128);
            let out_cap = (arg3 as usize).min(4096);
            if key_len == 0
                || out_cap == 0
                || !vmm::is_user_range_accessible(arg0, key_len, false)
                || !vmm::is_user_range_accessible(arg2, out_cap, true)
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let k_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, key_len) };
            let Ok(key_str) = core::str::from_utf8(k_bytes) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            if let Some(val) = crate::i18n::tr_opt(key_str) {
                let b = val.as_bytes();
                let n = b.len().min(out_cap);
                unsafe {
                    core::ptr::copy_nonoverlapping(b.as_ptr(), arg2 as *mut u8, n);
                }
                f.rax = n as u64;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        SYS_LIST_LOCALES => {
            let cap = (arg1 as usize).min(4096);
            if cap == 0 || !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut out = String::new();
            for loc in crate::i18n::available_locales() {
                out.push_str(&format!("{}|{}|{}\n", loc.code, loc.name, loc.english_name));
            }
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
        }
        SYS_CLIPBOARD_SET => {
            let len = (arg1 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            let mime = arg2 as u32;
            if len > 0 && !vmm::is_user_range_accessible(arg0, len, false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if len == 0 {
                crate::ui::ipc::clipboard_set("", mime);
                f.rax = 0;
            } else {
                let bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, len) };
                if let Ok(text) = core::str::from_utf8(bytes) {
                    crate::ui::ipc::clipboard_set(text, mime);
                    f.rax = 0;
                } else {
                    f.rax = SYSCALL_ERR;
                }
            }
        }
        SYS_CLIPBOARD_GET => {
            let cap = (arg1 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            if cap > 0 && !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if arg2 != 0 && !vmm::is_user_range_accessible(arg2, size_of::<u32>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let (data, mime, _) = crate::ui::ipc::clipboard_get();
            let b = data.as_bytes();
            let n = b.len().min(cap);
            if n > 0 {
                unsafe {
                    core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
                }
            }
            if arg2 != 0 {
                unsafe {
                    *(arg2 as *mut u32) = mime;
                }
            }
            f.rax = n as u64;
        }
        SYS_DND_BEGIN => {
            let handle = arg0;
            let len = (arg2 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            let mime = arg3 as u32;
            if len == 0 || !vmm::is_user_range_accessible(arg1, len, false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let bytes = unsafe { core::slice::from_raw_parts(arg1 as *const u8, len) };
            if let Ok(payload) = core::str::from_utf8(bytes) {
                crate::ui::ipc::dnd_begin(handle, payload, mime);
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        SYS_DND_TAKE_DROP => {
            let pid = crate::task::current_pid();
            let handle = arg0;
            let cap = (arg2 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            if cap > 0 && !vmm::is_user_range_accessible(arg1, cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if arg3 != 0 && !vmm::is_user_range_accessible(arg3, size_of::<u32>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if let Some((payload, mime)) = crate::ui::ipc::dnd_take_drop(pid, handle) {
                let b = payload.as_bytes();
                let n = b.len().min(cap);
                if n > 0 {
                    unsafe {
                        core::ptr::copy_nonoverlapping(b.as_ptr(), arg1 as *mut u8, n);
                    }
                }
                if arg3 != 0 {
                    unsafe {
                        *(arg3 as *mut u32) = mime;
                    }
                }
                f.rax = n as u64;
            } else {
                f.rax = 0;
            }
        }
        SYS_NOTIFY => {
            if !vmm::is_user_range_accessible(arg0, size_of::<NotifyDesc>(), false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let desc = unsafe { *(arg0 as *const NotifyDesc) };
            let tlen = (desc.title_len as usize).min(128);
            let blen = (desc.body_len as usize).min(256);
            if (tlen > 0 && !vmm::is_user_range_accessible(desc.title_ptr, tlen, false))
                || (blen > 0 && !vmm::is_user_range_accessible(desc.body_ptr, blen, false))
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let title = if tlen > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.title_ptr as *const u8, tlen) };
                core::str::from_utf8(b).unwrap_or("Notification")
            } else {
                "Notification"
            };
            let body = if blen > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.body_ptr as *const u8, blen) };
                core::str::from_utf8(b).unwrap_or("")
            } else {
                ""
            };
            let (pid, name, _, _) = crate::task::current_task_meta();
            let app_id = crate::task::current_task_app_id();
            let src = if name.is_empty() {
                format!("PID {}", pid)
            } else {
                name
            };
            let tone = crate::ui::notifications::NotifyTone::from_u32(desc.tone);
            crate::ui::notifications::push_from_app(&app_id, &src, title, body, tone);
            f.rax = 0;
        }
        SYS_WIN_CTL => {
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::push_win_ctl(pid, arg0, arg1, arg2) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_SHELL_OP => {
            // Any Ring 3 application may register/unregister its own System Tray icon;
            // `OPEN_PATH` requires `PROCESS_SPAWN` (used by Desktop and File Manager);
            // all other shell operations require the privileged `SYSTEM_SHELL` capability.
            let is_tray =
                arg0 == shell_op::TRAY_REGISTER || arg0 == shell_op::TRAY_UNREGISTER;
            if !is_tray {
                if arg0 == shell_op::OPEN_PATH {
                    if !require_cap(
                        crate::security::AppCapabilities::PROCESS_CTRL,
                        "SYS_SHELL_OP::OPEN_PATH",
                    ) {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                } else if !require_cap(
                    crate::security::AppCapabilities::SYSTEM_SHELL,
                    "SYS_SHELL_OP",
                ) {
                    f.rax = SYSCALL_ERR;
                    return true;
                }
            }
            let need = size_of::<ShellOpDesc>();
            if !vmm::is_user_range_accessible(arg1, need, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const ShellOpDesc) };
            let (pid, _, exec_path, _) = crate::task::current_task_meta();
            let read_in_str = |ptr: u64, len: u64, max: usize| -> Option<String> {
                let n = (len as usize).min(max);
                if n == 0 || !vmm::is_user_range_accessible(ptr, n, false) {
                    return None;
                }
                let b = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                core::str::from_utf8(b).ok().map(String::from)
            };
            let write_out_str = |d: &mut ShellOpDesc, text: &str, max_cap: usize| -> bool {
                let cap = (d.out_cap as usize).min(max_cap);
                let take = text.len().min(cap);
                if take > 0 && !vmm::is_user_range_accessible(d.out_ptr, take, true) {
                    return false;
                }
                if take > 0 {
                    unsafe {
                        core::ptr::copy_nonoverlapping(text.as_ptr(), d.out_ptr as *mut u8, take);
                    }
                }
                d.out_len = take as u64;
                true
            };

            let ok = match arg0 {
                shell_op::GET_WORK_AREA => {
                    let (wa, sw, sh, ws) = crate::ui::shell_svc::geometry();
                    desc.a = wa.x;
                    desc.b = wa.y;
                    desc.c = wa.w;
                    desc.d = wa.h;
                    desc.aux0 = sw as u64;
                    desc.aux1 = sh as u64;
                    desc.aux2 = ws as u64;
                    true
                }
                shell_op::GET_ACTIVE_USER => {
                    let u = crate::security::active_user();
                    let line = format!("{}|{}/Desktop|{}", u.username, u.home_dir, u.display_name);
                    write_out_str(&mut desc, &line, 512)
                }
                shell_op::OPEN_PATH => {
                    if let Some(p) = read_in_str(desc.in_ptr, desc.in_len, 384) {
                        crate::ui::shell_svc::queue_action(
                            crate::ui::shell_svc::ShellPendingAction::OpenPath(p),
                        );
                        true
                    } else {
                        false
                    }
                }
                shell_op::OPEN_DESKTOP_MENU => {
                    let selected_paths = if desc.in_ptr != 0 && desc.in_len > 0 {
                        read_in_str(desc.in_ptr, desc.in_len, 4096)
                            .map(|raw| {
                                raw.lines()
                                    .map(str::trim)
                                    .filter(|l| l.starts_with('/'))
                                    .map(String::from)
                                    .collect()
                            })
                            .unwrap_or_default()
                    } else {
                        alloc::vec::Vec::new()
                    };
                    crate::ui::shell_svc::queue_action(
                        crate::ui::shell_svc::ShellPendingAction::OpenDesktopMenu {
                            x: desc.a,
                            y: desc.b,
                            on_shortcut: (desc.c & 1) != 0,
                            can_edit: (desc.c & 2) != 0,
                            can_open_with: (desc.c & 4) != 0,
                            selected_paths,
                        },
                    );
                    true
                }
                shell_op::REGISTER_DESKTOP => {
                    if exec_path.eq_ignore_ascii_case(crate::ui::shell_svc::DESKTOP_SHELL_PATH) {
                        crate::ui::shell_svc::register_desktop_pid(pid).is_ok()
                    } else {
                        serial_println!(
                            "[SECURITY] Denied PID={} ('{}') REGISTER_DESKTOP from untrusted path",
                            pid,
                            exec_path
                        );
                        false
                    }
                }
                shell_op::GET_DESKTOP_GEN => {
                    let (fs_gen, user_gen, reset_gen) = crate::ui::shell_svc::generations();
                    desc.aux0 = fs_gen;
                    desc.aux1 = user_gen;
                    desc.aux2 = reset_gen;
                    true
                }
                shell_op::LIST_INSTALLED_APPS => {
                    let mut out = String::new();
                    for pkg in crate::task::artapp::installed_apps() {
                        if pkg.manifest.category.eq_ignore_ascii_case("Shell")
                            || pkg.manifest.category.eq_ignore_ascii_case("Diagnostic")
                            || pkg.manifest.category.eq_ignore_ascii_case("CLI")
                            || pkg.manifest.id == "artan.installer"
                            || pkg.manifest.id == crate::ui::shell_svc::DESKTOP_SHELL_ID
                            || pkg.manifest.id == crate::ui::shell_svc::PANEL_SHELL_ID
                        {
                            continue;
                        }
                        let name = pkg.localized_name().replace('|', "/");
                        let id = pkg.manifest.id.replace('|', "/");
                        let cat = pkg.manifest.category.replace('|', "/");
                        let descr = pkg.localized_description().replace('|', "/");
                        out.push_str(&format!("{}|{}|{}|{}|{}\n", pkg.path, name, id, cat, descr));
                    }
                    write_out_str(&mut desc, &out, 16384)
                }
                shell_op::TRIGGER_ACTION => {
                    crate::ui::shell_svc::queue_action(
                        crate::ui::shell_svc::ShellPendingAction::TriggerAction(desc.a),
                    );
                    true
                }
                shell_op::LIST_WINDOWS => {
                    let mut out = String::new();
                    for line in crate::ui::window_snapshot_lines() {
                        out.push_str(&line);
                        out.push('\n');
                    }
                    write_out_str(&mut desc, &out, 8192)
                }
                shell_op::CONTROL_WINDOW => {
                    crate::ui::shell_svc::queue_action(
                        crate::ui::shell_svc::ShellPendingAction::ControlWindow {
                            win_id: desc.a as u32,
                            op: desc.b,
                        },
                    );
                    true
                }
                shell_op::GET_SHELL_STATE => {
                    let snap = crate::ui::shell_svc::format_shell_state_snapshot();
                    write_out_str(&mut desc, &snap, 16384)
                }
                shell_op::SET_REGIONS => {
                    let count = (desc.in_len as usize).min(16);
                    let byte_len = count.saturating_mul(size_of::<ShellRegion>());
                    if count > 0 && !vmm::is_user_range_accessible(desc.in_ptr, byte_len, false) {
                        false
                    } else {
                        let mut regs = alloc::vec::Vec::with_capacity(count);
                        for i in 0..count {
                            let ptr = (desc.in_ptr as *const ShellRegion).wrapping_add(i);
                            regs.push(unsafe { core::ptr::read_unaligned(ptr) });
                        }
                        crate::ui::shell_svc::set_panel_regions(&regs, desc.a != 0, desc.b != 0);
                        true
                    }
                }
                shell_op::SHELL_MUTATE => {
                    if let Some(cmd) = read_in_str(desc.in_ptr, desc.in_len, 512) {
                        crate::ui::shell_svc::queue_action(
                            crate::ui::shell_svc::ShellPendingAction::ShellMutate(cmd),
                        );
                        true
                    } else {
                        false
                    }
                }
                shell_op::SEARCH_FILES => {
                    let q = read_in_str(desc.in_ptr, desc.in_len, 128).unwrap_or_default();
                    let found = crate::ui::shell_svc::search_user_files(&q);
                    write_out_str(&mut desc, &found, 4096)
                }
                shell_op::REGISTER_SHELL => {
                    if exec_path.eq_ignore_ascii_case(crate::ui::shell_svc::PANEL_SHELL_PATH) {
                        crate::ui::shell_svc::register_panel_pid(pid).is_ok()
                    } else {
                        serial_println!(
                            "[SECURITY] Denied PID={} ('{}') REGISTER_SHELL from untrusted path",
                            pid,
                            exec_path
                        );
                        false
                    }
                }
                shell_op::TRAY_REGISTER => {
                    if crate::ui::ipc::window_belongs_to(pid, desc.aux0) {
                        let raw = read_in_str(desc.in_ptr, desc.in_len, 160).unwrap_or_default();
                        let (icon, tip) = raw.split_once('|').unwrap_or((raw.as_str(), ""));
                        crate::ui::shell_svc::register_tray_icon(
                            pid,
                            desc.aux0,
                            icon.trim(),
                            tip.trim(),
                        );
                        true
                    } else {
                        false
                    }
                }
                shell_op::TRAY_UNREGISTER => {
                    crate::ui::shell_svc::unregister_tray_icon(pid, desc.aux0);
                    true
                }
                shell_op::HIT_TEST_WINDOW => {
                    desc.a = if crate::ui::shell_svc::has_visible_window_at(desc.a, desc.b) {
                        1
                    } else {
                        0
                    };
                    true
                }
                shell_op::LIST_CONTEXT_MENUS => {
                    let clean = |s: &str| s.replace('|', "/").replace('\n', " ");
                    let mut out = String::new();
                    for ent in crate::task::artapp::list_context_menu_entries() {
                        out.push_str(&format!(
                            "{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                            clean(&ent.app_id),
                            clean(&ent.app_path),
                            clean(&ent.group_label),
                            clean(&ent.group_icon),
                            clean(&ent.item_id),
                            clean(&ent.target),
                            clean(&ent.item_icon),
                            clean(&ent.label),
                            clean(&ent.args_template),
                        ));
                    }
                    write_out_str(&mut desc, &out, 16384)
                }
                _ => false,
            };

            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut ShellOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        SYS_DIALOG => {
            let need = size_of::<SysDialogDesc>();
            if !vmm::is_user_range_accessible(arg1, need, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const SysDialogDesc) };
            let pid = crate::task::current_pid();
            let read_str = |ptr: u64, len: u64, max: usize| -> String {
                let n = (len as usize).min(max);
                if n == 0 || !vmm::is_user_range_accessible(ptr, n, false) {
                    return String::new();
                }
                let b = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                core::str::from_utf8(b).map(String::from).unwrap_or_default()
            };
            let ok = match arg0 {
                dialog_op::OPEN => {
                    if !crate::ui::ipc::window_belongs_to(pid, desc.win_handle) {
                        false
                    } else {
                        use crate::ui::dialog::{DialogRequest, DialogTone, FileDialogMode};
                        let tone = match desc.tone {
                            1 => DialogTone::Warning,
                            2 => DialogTone::Error,
                            3 => DialogTone::Question,
                            4 => DialogTone::Security,
                            _ => DialogTone::Info,
                        };
                        let title = read_str(desc.title_ptr, desc.title_len, 160);
                        let body = read_str(desc.body_ptr, desc.body_len, 512);
                        let init = read_str(desc.init_ptr, desc.init_len, 4096);
                        let tag = format!("app_{}", desc.tag);
                        let req = match desc.kind {
                            dialog_kind::CONFIRM => DialogRequest::Confirm {
                                tag,
                                tone,
                                title,
                                body,
                                ok_label: if init.is_empty() {
                                    crate::i18n::tr("common.ok", "OK")
                                } else {
                                    init
                                },
                            },
                            dialog_kind::INPUT => DialogRequest::Input {
                                tag,
                                tone,
                                title,
                                prompt: body,
                                initial: init,
                                password: desc.color_rgb != 0,
                                ok_label: crate::i18n::tr("common.ok", "OK"),
                            },
                            dialog_kind::FILE_OPEN => DialogRequest::File {
                                tag,
                                mode: FileDialogMode::Open,
                                title,
                                initial_dir: if body.is_empty() {
                                    crate::security::active_user().home_dir
                                } else {
                                    body
                                },
                                initial_name: init,
                            },
                            dialog_kind::FILE_SAVE => DialogRequest::File {
                                tag,
                                mode: FileDialogMode::SaveAs,
                                title,
                                initial_dir: if body.is_empty() {
                                    crate::security::active_user().home_dir
                                } else {
                                    body
                                },
                                initial_name: init,
                            },
                            dialog_kind::ADMIN_AUTH => DialogRequest::AdminAuth {
                                tag,
                                title: if title.is_empty() {
                                    crate::i18n::tr("uac.title", "Administrator Authentication")
                                } else {
                                    title
                                },
                                prompt: if body.is_empty() {
                                    if crate::security::admin_auth_mode()
                                        == crate::security::AdminAuthMode::Confirm
                                    {
                                        crate::i18n::tr(
                                            "uac.confirm_prompt",
                                            "Allow this operation to proceed with administrator privileges?",
                                        )
                                    } else {
                                        crate::i18n::tr(
                                            "uac.prompt",
                                            "Enter Administrator password to continue:",
                                        )
                                    }
                                } else {
                                    body
                                },
                                app_name: init,
                            },
                            dialog_kind::COLOR_PICKER => DialogRequest::ColorPicker {
                                tag,
                                title: if title.is_empty() {
                                    crate::i18n::tr("dialog.color_picker", "Select Color")
                                } else {
                                    title
                                },
                                initial_rgb: desc.color_rgb & 0x00FF_FFFF,
                            },
                            dialog_kind::PROPERTIES => DialogRequest::Properties {
                                tag,
                                path: body,
                            },
                            dialog_kind::OPEN_WITH => DialogRequest::OpenWith {
                                tag,
                                path: body,
                            },
                            dialog_kind::DELETE_CONFIRM => DialogRequest::DeleteConfirm {
                                tag,
                                title,
                                body,
                                paths: init
                                    .lines()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(String::from)
                                    .collect(),
                                permanent: desc.color_rgb != 0,
                            },
                            _ => DialogRequest::Message {
                                tag,
                                tone,
                                title,
                                body,
                            },
                        };
                        crate::ui::request_remote_dialog(req, desc.win_handle, desc.tag);
                        true
                    }
                }
                dialog_op::TAKE_RESULT => {
                    if let Some((tag, accepted, color_rgb, text)) =
                        crate::ui::ipc::take_dialog_result(pid, desc.win_handle)
                    {
                        desc.tag = tag;
                        desc.accepted = if accepted { 1 } else { 0 };
                        desc.color_rgb = color_rgb;
                        let cap = (desc.out_cap as usize).min(1024);
                        let take = text.len().min(cap);
                        if take > 0 && vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    text.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                            desc.out_len = take as u64;
                        } else {
                            desc.out_len = 0;
                        }
                        true
                    } else {
                        false
                    }
                }
                dialog_op::TAKE_OPEN_ARGS => {
                    if let Some(args) = crate::ui::ipc::take_open_args(pid, desc.win_handle) {
                        let cap = (desc.out_cap as usize).min(1024);
                        let take = args.len().min(cap);
                        if take > 0 && vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    args.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                            desc.out_len = take as u64;
                        } else {
                            desc.out_len = 0;
                        }
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut SysDialogDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        SYS_INPUT_POLL => {
            if !vmm::is_user_range_accessible(arg1, size_of::<RawInputState>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let pid = crate::task::current_pid();
            if !crate::ui::ipc::window_belongs_to(pid, arg0) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let state = if crate::ui::ipc::focused_ipc_handle() == Some(arg0) {
                let (keys_lo, keys_hi) = crate::drivers::keyboard::raw_key_state();
                let (mouse_dx, mouse_dy) = crate::drivers::mouse::take_raw_deltas();
                RawInputState {
                    keys_lo,
                    keys_hi,
                    mouse_dx,
                    mouse_dy,
                    mouse_buttons: crate::drivers::mouse::buttons_mask() as u32,
                    pointer_locked: if crate::drivers::mouse::is_pointer_locked() {
                        1
                    } else {
                        0
                    },
                }
            } else {
                RawInputState::default()
            };
            unsafe {
                core::ptr::write_unaligned(arg1 as *mut RawInputState, state);
            }
            f.rax = 0;
        }
        _ => return false,
    }
    true
}
