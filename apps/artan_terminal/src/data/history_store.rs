pub const HISTORY_PATH: &str = "/Data/Apps/artan.terminal/history.txt";

pub const HELP_TOPICS: &[&str] = &["script", "core", "fs", "apps", "ui", "sys", "hw"];

pub const BUILTIN_CMDS: &[&str] = &[
    // Help & Artan Script (.artsc)
    "help", "?", "set", "let", "unset", "vars", "echo", "print", "if", "elif", "else", "end",
    "for", "while", "break", "continue", "fn", "return", "exit", "source", "read_file",
    "write_file", "sleep", "notify", "artsc", "artand", "paths", "bg", "jobs", "joblog", "jobkill",
    "listdir", "sysinfo", "hello",
    // Core Apps
    "terminal", "filemanager", "settings", "monitor", "notepad", "calculator", "photos", "video",
    "media", "camera", "capture", "clock", "archive", "devices", "installer", "uikit", "crashtest",
    "desktop", "shell",
    // Shell & System Commands
    "ls", "cd", "pwd", "cat", "write", "mkdir", "rm", "stat", "mount", "unmount", "mkfs", "chmod",
    "chown", "ln", "sync", "disk", "fsck", "eject", "open", "run", "artapp", "autostart", "wm",
    "tasks", "ps", "kill", "crashes", "grep", "head", "tail", "wc", "sort", "uniq", "theme",
    "wallpaper", "screenshot", "record", "panel", "fx", "anim", "perf", "ws", "snap", "clip",
    "display", "audio", "net", "dhcp", "ping", "dns", "ntp", "curl", "crypto", "bt", "battery",
    "acpi", "thermal", "power", "cpuinfo", "gpu", "storage", "usb", "lspci", "drv", "service",
    "location", "gps", "vault", "perm", "secinfo", "caps", "date", "tz", "datefmt", "kbd", "lang",
    "font", "ver", "uname", "whoami", "users", "su", "sudo", "session", "recovery", "bootscreen",
    "mem", "uptime", "clear", "reboot", "shutdown",
];

