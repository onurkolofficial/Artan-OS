//! # Artan OS Scheduled Task & Startup Daemon (`artand` — Phase 26A)
//!
//! Protected `[SVC]` system daemon (`artan.svc.artand`) managing persistent
//! `@boot`, `@every <Ns|Nm|Nh>`, and 5-field cron (`min hour dom mon dow`) tasks
//! configured in `/Data/System/artand.cfg` and logged to `/Data/Logs/System/artand.log`.
//!
//! Integrates seamlessly with System Monitor's **Services** tab (Start / Stop / Restart)
//! and the interactive `artand` shell command.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::drivers::{rtc, timer};
use crate::fs;
use crate::serial_println;
use crate::shell::{self, StringShellSink};
use crate::sync::IrqSpinLock;

pub const ARTAND_SVC_ID: &str = "artan.svc.artand";
pub const ARTAND_SVC_NAME: &str = "Artan Task Scheduler (artand)";
pub const ARTAND_CFG_PATH: &str = "/Data/System/artand.cfg";
pub const ARTAND_LOG_PATH: &str = "/Data/Logs/System/artand.log";
const MAX_LOG_BYTES: usize = 16 * 1024;

#[derive(Clone)]
pub struct ScheduledTask {
    pub id: String,
    pub enabled: bool,
    pub schedule: String,
    pub command: String,
    pub description: String,
    pub last_run_ms: u64,
    pub last_exit: Option<i32>,
    pub run_count: u32,
    pub boot_fired: bool,
    pub last_cron_minute_key: u64,
}

struct ArtandState {
    tasks: Vec<ScheduledTask>,
    total_runs: u64,
    loaded: bool,
}

impl ArtandState {
    const fn new() -> Self {
        Self {
            tasks: Vec::new(),
            total_runs: 0,
            loaded: false,
        }
    }
}

static ARTAND: IrqSpinLock<ArtandState> = IrqSpinLock::new(ArtandState::new());
static ARTAND_RUNNING: AtomicBool = AtomicBool::new(false);
static ARTAND_PID: AtomicU64 = AtomicU64::new(0);

fn default_tasks() -> Vec<ScheduledTask> {
    alloc::vec![
        ScheduledTask {
            id: String::from("temp_cleanup"),
            enabled: false,
            schedule: String::from("@every 30m"),
            command: String::from("/System/Scripts/cleanup_temp.artsc"),
            description: String::from("Clean old temporary files"),
            last_run_ms: 0,
            last_exit: None,
            run_count: 0,
            boot_fired: false,
            last_cron_minute_key: 0,
        },
        ScheduledTask {
            id: String::from("boot_sysinfo"),
            enabled: false,
            schedule: String::from("@boot"),
            command: String::from("/System/Scripts/sysinfo.artsc"),
            description: String::from("Record system info snapshot at boot"),
            last_run_ms: 0,
            last_exit: None,
            run_count: 0,
            boot_fired: false,
            last_cron_minute_key: 0,
        },
    ]
}

fn load_config_locked(st: &mut ArtandState) {
    st.tasks.clear();
    if let Ok(bytes) = fs::read_file(ARTAND_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let mut parts = t.splitn(5, '|');
                let Some(id) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let enabled = parts
                    .next()
                    .map(|s| {
                        let l = s.trim();
                        l.eq_ignore_ascii_case("on")
                            || l.eq_ignore_ascii_case("true")
                            || l == "1"
                    })
                    .unwrap_or(false);
                let Some(schedule) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let Some(command) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let description = parts.next().map(str::trim).unwrap_or("");
                st.tasks.push(ScheduledTask {
                    id: String::from(id),
                    enabled,
                    schedule: String::from(schedule),
                    command: String::from(command),
                    description: String::from(description),
                    last_run_ms: 0,
                    last_exit: None,
                    run_count: 0,
                    boot_fired: false,
                    last_cron_minute_key: 0,
                });
            }
        }
    }
    if st.tasks.is_empty() {
        st.tasks = default_tasks();
        save_config_locked(st);
    }
    st.loaded = true;
}

fn save_config_locked(st: &ArtandState) {
    let mut out = String::from(
        "# Artan OS Scheduled Task Daemon Configuration (/Data/System/artand.cfg)\n\
         # Format: id|on/off|schedule(@boot | @every Ns/Nm/Nh | min hour dom mon dow)|command|description\n",
    );
    for t in &st.tasks {
        let clean = |s: &str| s.replace('|', "/").replace('\n', " ");
        out.push_str(&format!(
            "{}|{}|{}|{}|{}\n",
            clean(&t.id),
            if t.enabled { "on" } else { "off" },
            clean(&t.schedule),
            clean(&t.command),
            clean(&t.description),
        ));
    }
    let _ = fs::create_dir("/Data/System");
    if fs::write_file(ARTAND_CFG_PATH, out.as_bytes()).is_ok() {
        let _ = fs::sync();
    }
}

fn append_log(entry: &str) {
    let _ = fs::create_dir("/Data/Logs");
    let _ = fs::create_dir("/Data/Logs/System");
    let mut buf = fs::read_file(ARTAND_LOG_PATH)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    buf.push_str(entry);
    if !entry.ends_with('\n') {
        buf.push('\n');
    }
    if buf.len() > MAX_LOG_BYTES {
        let cut = buf.len() - MAX_LOG_BYTES;
        if let Some(nl) = buf[cut..].find('\n') {
            buf = String::from(&buf[cut + nl + 1..]);
        } else {
            buf = String::from(&buf[cut..]);
        }
    }
    if fs::write_file(ARTAND_LOG_PATH, buf.as_bytes()).is_ok() {
        let _ = fs::sync();
    }
}

/// Parses `@every <N>s|m|h` into milliseconds (minimum 1000 ms).
fn parse_every_ms(sched: &str) -> Option<u64> {
    let rest = sched.trim().strip_prefix("@every")?.trim();
    if rest.len() < 2 {
        return None;
    }
    let unit = rest.as_bytes()[rest.len() - 1].to_ascii_lowercase();
    let num = rest[..rest.len() - 1].trim().parse::<u64>().ok()?;
    if num == 0 {
        return None;
    }
    let ms = match unit {
        b's' => num.saturating_mul(1_000),
        b'm' => num.saturating_mul(60_000),
        b'h' => num.saturating_mul(3_600_000),
        _ => return None,
    };
    Some(ms.max(1_000))
}

fn match_cron_field(field: &str, value: u8) -> bool {
    for part in field.split(',') {
        let p = part.trim();
        if p == "*" {
            return true;
        }
        if let Some(step_s) = p.strip_prefix("*/") {
            if let Ok(step) = step_s.parse::<u8>() {
                if step > 0 && value % step == 0 {
                    return true;
                }
            }
            continue;
        }
        if let Some((a_s, b_s)) = p.split_once('-') {
            if let (Ok(a), Ok(b)) = (a_s.parse::<u8>(), b_s.parse::<u8>()) {
                if value >= a && value <= b {
                    return true;
                }
            }
            continue;
        }
        if let Ok(exact) = p.parse::<u8>() {
            if value == exact {
                return true;
            }
        }
    }
    false
}

fn cron_matches(sched: &str, dt: rtc::RtcDateTime) -> bool {
    let fields: Vec<&str> = sched.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    // RTC weekday: 1=Mon..7=Sun; cron dow accepts 0 or 7 for Sunday, 1..6 for Mon..Sat.
    let dow = if dt.weekday == 7 { 0 } else { dt.weekday };
    let dow_match = match_cron_field(fields[4], dow)
        || (dow == 0 && match_cron_field(fields[4], 7));
    match_cron_field(fields[0], dt.minute)
        && match_cron_field(fields[1], dt.hour)
        && match_cron_field(fields[2], dt.day)
        && match_cron_field(fields[3], dt.month)
        && dow_match
}

fn run_task_command(id: &str, cmd: &str) -> i32 {
    let mut cap = StringShellSink::new();
    let code = shell::execute_command_with_status(cmd, &mut cap);
    let dt = rtc::now_local();
    let first_line = cap.buf.lines().next().unwrap_or("").trim();
    let snippet = if first_line.len() > 80 {
        &first_line[..80]
    } else {
        first_line
    };
    let line = format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] task='{}' exit={} cmd='{}' out='{}'",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, id, code, cmd, snippet
    );
    append_log(&line);
    serial_println!("[ARTAND] {}", line);
    code
}

fn artand_worker_loop() {
    while ARTAND_RUNNING.load(Ordering::Acquire) {
        let now_ms = timer::uptime_ms();
        let dt = rtc::now_local();
        let min_key: u64 = ((dt.year as u64) << 24)
            | ((dt.month as u64) << 18)
            | ((dt.day as u64) << 12)
            | ((dt.hour as u64) << 6)
            | (dt.minute as u64);

        let due: Vec<(String, String)> = {
            let mut st = ARTAND.lock();
            if !st.loaded {
                load_config_locked(&mut st);
            }
            let mut list = Vec::new();
            for t in &mut st.tasks {
                if !t.enabled {
                    continue;
                }
                let sched = t.schedule.trim();
                let fire = if sched.eq_ignore_ascii_case("@boot") {
                    if !t.boot_fired {
                        t.boot_fired = true;
                        true
                    } else {
                        false
                    }
                } else if let Some(interval_ms) = parse_every_ms(sched) {
                    if t.last_run_ms == 0 || now_ms.saturating_sub(t.last_run_ms) >= interval_ms {
                        t.last_run_ms = now_ms;
                        true
                    } else {
                        false
                    }
                } else if cron_matches(sched, dt) && t.last_cron_minute_key != min_key {
                    t.last_cron_minute_key = min_key;
                    t.last_run_ms = now_ms;
                    true
                } else {
                    false
                };
                if fire {
                    list.push((t.id.clone(), t.command.clone()));
                }
            }
            list
        };

        for (id, cmd) in due {
            if !ARTAND_RUNNING.load(Ordering::Acquire) {
                break;
            }
            let code = run_task_command(&id, &cmd);
            let mut st = ARTAND.lock();
            st.total_runs += 1;
            if let Some(t) = st.tasks.iter_mut().find(|x| x.id == id) {
                t.last_exit = Some(code);
                t.run_count = t.run_count.saturating_add(1);
                t.last_run_ms = timer::uptime_ms();
            }
        }

        super::sleep_ms(1000);
    }

    ARTAND_PID.store(0, Ordering::Release);
    serial_println!("[ARTAND] Scheduled Task Daemon stopped cleanly.");
}

/// Initializes `/Data/System/artand.cfg` and starts the `artand` daemon thread at boot.
pub fn init_and_start() {
    {
        let mut st = ARTAND.lock();
        if !st.loaded {
            load_config_locked(&mut st);
        }
    }
    let _ = start_daemon();
}

pub fn start_daemon() -> Result<u64, &'static str> {
    if ARTAND_RUNNING.load(Ordering::Acquire) {
        let p = ARTAND_PID.load(Ordering::Acquire);
        if p != 0 && super::is_pid_running(p) {
            return Ok(p);
        }
    }
    ARTAND_RUNNING.store(true, Ordering::Release);
    let pid = super::spawn_kernel_thread("artand", artand_worker_loop);
    ARTAND_PID.store(pid, Ordering::Release);
    serial_println!("[ARTAND] Started '{}' (PID={}).", ARTAND_SVC_ID, pid);
    Ok(pid)
}

pub fn stop_daemon() -> Result<(), &'static str> {
    if !ARTAND_RUNNING.load(Ordering::Acquire) {
        return Err("ARTAND: service is already stopped");
    }
    ARTAND_RUNNING.store(false, Ordering::Release);
    let pid = ARTAND_PID.swap(0, Ordering::AcqRel);
    if pid != 0 {
        let _ = super::kill_pid_force(pid);
    }
    serial_println!("[ARTAND] Stopped '{}' (PID={}).", ARTAND_SVC_ID, pid);
    Ok(())
}

pub fn restart_daemon() -> Result<u64, &'static str> {
    let _ = stop_daemon();
    start_daemon()
}

pub fn is_running() -> bool {
    ARTAND_RUNNING.load(Ordering::Acquire) && ARTAND_PID.load(Ordering::Acquire) != 0
}

pub fn daemon_pid() -> u64 {
    ARTAND_PID.load(Ordering::Acquire)
}

pub fn is_artand_pid(pid: u64) -> bool {
    let p = ARTAND_PID.load(Ordering::Acquire);
    p != 0 && p == pid
}

fn matches_service_id(target: &str) -> bool {
    let t = target.trim();
    if t.eq_ignore_ascii_case(ARTAND_SVC_ID)
        || t.eq_ignore_ascii_case("artand")
        || t.eq_ignore_ascii_case("scheduler")
    {
        return true;
    }
    if let Ok(p) = t.parse::<u64>() {
        return is_artand_pid(p);
    }
    false
}

/// Service registry hook for `SYS_DRV_OP (LOAD_DRIVER)` / System Monitor Start button.
pub fn start_by_id(target: &str) -> Option<Result<u64, &'static str>> {
    if matches_service_id(target) {
        Some(start_daemon())
    } else {
        None
    }
}

/// Service registry hook for `SYS_DRV_OP (UNLOAD_DRIVER)` / System Monitor Stop button.
pub fn stop_by_id(target: &str) -> Option<Result<(), &'static str>> {
    if matches_service_id(target) {
        Some(stop_daemon())
    } else {
        None
    }
}

/// Service registry hook for `SYS_DRV_OP (RESTART_DRIVER)` / System Monitor Restart button.
pub fn restart_by_id(target: &str) -> Option<Result<u64, &'static str>> {
    if matches_service_id(target) {
        Some(restart_daemon())
    } else {
        None
    }
}

/// Formats `artan.svc.artand` as a 9-column service row for `format_services_table()`.
pub fn format_service_line() -> String {
    let st = ARTAND.lock();
    let total = st.tasks.len();
    let active = st.tasks.iter().filter(|t| t.enabled).count();
    let runs = st.total_runs;
    drop(st);

    let running = is_running();
    let state = if running { "Running" } else { "Stopped" };
    let pid = daemon_pid();
    format!(
        "{}|{}|SYS|System|{}|{}|Trusted (Artan Official)|daemon|{}/{} tasks enabled, {} runs\n",
        ARTAND_SVC_ID, ARTAND_SVC_NAME, state, pid, active, total, runs
    )
}

pub fn list_tasks() -> Vec<ScheduledTask> {
    let mut st = ARTAND.lock();
    if !st.loaded {
        load_config_locked(&mut st);
    }
    st.tasks.clone()
}

pub fn add_task(id: &str, schedule: &str, command: &str, description: &str) -> Result<(), &'static str> {
    let clean_id = id.trim();
    let clean_sched = schedule.trim();
    let clean_cmd = command.trim();
    if clean_id.is_empty() || clean_sched.is_empty() || clean_cmd.is_empty() {
        return Err("id, schedule, and command are required");
    }
    // Validate schedule format
    let valid = clean_sched.eq_ignore_ascii_case("@boot")
        || parse_every_ms(clean_sched).is_some()
        || clean_sched.split_whitespace().count() == 5;
    if !valid {
        return Err("invalid schedule (use @boot, @every <Ns|Nm|Nh>, or 5-field cron)");
    }

    let mut st = ARTAND.lock();
    if !st.loaded {
        load_config_locked(&mut st);
    }
    if let Some(existing) = st.tasks.iter_mut().find(|t| t.id.eq_ignore_ascii_case(clean_id)) {
        existing.schedule = String::from(clean_sched);
        existing.command = String::from(clean_cmd);
        existing.description = String::from(description.trim());
        existing.enabled = true;
    } else {
        st.tasks.push(ScheduledTask {
            id: String::from(clean_id),
            enabled: true,
            schedule: String::from(clean_sched),
            command: String::from(clean_cmd),
            description: String::from(description.trim()),
            last_run_ms: 0,
            last_exit: None,
            run_count: 0,
            boot_fired: false,
            last_cron_minute_key: 0,
        });
    }
    save_config_locked(&st);
    Ok(())
}

pub fn set_task_enabled(id: &str, enabled: bool) -> Result<(), &'static str> {
    let mut st = ARTAND.lock();
    if !st.loaded {
        load_config_locked(&mut st);
    }
    let Some(t) = st.tasks.iter_mut().find(|t| t.id.eq_ignore_ascii_case(id.trim())) else {
        return Err("scheduled task not found");
    };
    t.enabled = enabled;
    save_config_locked(&st);
    Ok(())
}

pub fn remove_task(id: &str) -> Result<(), &'static str> {
    let mut st = ARTAND.lock();
    if !st.loaded {
        load_config_locked(&mut st);
    }
    let prev = st.tasks.len();
    st.tasks.retain(|t| !t.id.eq_ignore_ascii_case(id.trim()));
    if st.tasks.len() == prev {
        return Err("scheduled task not found");
    }
    save_config_locked(&st);
    Ok(())
}

pub fn run_task_now(id: &str) -> Result<i32, &'static str> {
    let cmd = {
        let mut st = ARTAND.lock();
        if !st.loaded {
            load_config_locked(&mut st);
        }
        st.tasks
            .iter()
            .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
            .map(|t| (t.id.clone(), t.command.clone()))
            .ok_or("scheduled task not found")?
    };
    let code = run_task_command(&cmd.0, &cmd.1);
    let mut st = ARTAND.lock();
    st.total_runs += 1;
    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == cmd.0) {
        t.last_exit = Some(code);
        t.run_count = t.run_count.saturating_add(1);
        t.last_run_ms = timer::uptime_ms();
    }
    Ok(code)
}

pub fn read_log() -> String {
    fs::read_file(ARTAND_LOG_PATH)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default()
}
