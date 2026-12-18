//! # Per-Application Persistent Logger (`sdk/libartan/src/logger.rs`)
//!
//! Standardized Ring 3 application logging persisting timestamped entries to
//! `/Data/Logs/{app.id}/log.txt` with automatic directory creation and bounded
//! file rotation (keeps the latest `32 KiB`).

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use crate::{create_dir, datetime, getpid, read_file_vec, write_file};

/// Root directory for all system and application logs.
pub const LOGS_ROOT: &str = "/Data/Logs";

/// Maximum log file size before trimming older lines (`32 KiB`).
const MAX_LOG_BYTES: usize = 32 * 1024;
const TRIM_KEEP_BYTES: usize = 20 * 1024;

/// Severity level tag for structured application log lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// Returns the canonical log directory path `/Data/Logs/{app_id}`.
pub fn app_log_dir(app_id: &str) -> String {
    format!("{}/{}", LOGS_ROOT, app_id)
}

/// Returns the canonical log file path `/Data/Logs/{app_id}/log.txt`.
pub fn app_log_path(app_id: &str) -> String {
    format!("{}/{}/log.txt", LOGS_ROOT, app_id)
}

/// Structured logger bound to a single `app_id` (`/Data/Logs/{app.id}/log.txt`).
#[derive(Clone)]
pub struct AppLogger {
    app_id: String,
    dir: String,
    path: String,
}

impl AppLogger {
    pub fn new(app_id: &str) -> Self {
        Self {
            app_id: String::from(app_id),
            dir: app_log_dir(app_id),
            path: app_log_path(app_id),
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    pub fn log(&self, level: LogLevel, message: &str) -> bool {
        if self.app_id.is_empty() {
            return false;
        }
        let _ = create_dir("/Data");
        let _ = create_dir(LOGS_ROOT);
        let _ = create_dir(&self.dir);

        let mut content = read_file_vec(&self.path)
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();

        if content.len() > MAX_LOG_BYTES {
            let cut = content.len().saturating_sub(TRIM_KEEP_BYTES);
            if let Some(nl) = content[cut..].find('\n') {
                content = String::from(&content[cut + nl + 1..]);
            } else {
                content.clear();
            }
        }

        let pid = getpid();
        if let Some(dt) = datetime() {
            let _ = writeln!(
                content,
                "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] [{}] [PID={}] {}",
                dt.year,
                dt.month,
                dt.day,
                dt.hour,
                dt.minute,
                dt.second,
                level.as_str(),
                pid,
                message
            );
        } else {
            let _ = writeln!(content, "[{}] [PID={}] {}", level.as_str(), pid, message);
        }

        write_file(&self.path, content.as_bytes()).is_some()
    }

    pub fn info(&self, message: &str) -> bool {
        self.log(LogLevel::Info, message)
    }

    pub fn warn(&self, message: &str) -> bool {
        self.log(LogLevel::Warn, message)
    }

    pub fn error(&self, message: &str) -> bool {
        self.log(LogLevel::Error, message)
    }
}

/// Convenience helper writing an `[INFO]` line to `/Data/Logs/{app_id}/log.txt`.
pub fn log_info(app_id: &str, message: &str) -> bool {
    AppLogger::new(app_id).info(message)
}

/// Convenience helper writing a `[WARN]` line to `/Data/Logs/{app_id}/log.txt`.
pub fn log_warn(app_id: &str, message: &str) -> bool {
    AppLogger::new(app_id).warn(message)
}

/// Convenience helper writing an `[ERROR]` line to `/Data/Logs/{app_id}/log.txt`.
pub fn log_error(app_id: &str, message: &str) -> bool {
    AppLogger::new(app_id).error(message)
}
