# Artan Scripting Engine (`.artsc`), Background Jobs & `artand` Scheduler (Phase 26A)

Artan OS ships a built-in, zero-dependency, pure-integer **Artan Script (`.artsc`)** interpreter (`kernel/src/script.rs`), an asynchronous background command runner (`kernel/src/task/jobs.rs`), and the persistent **`artand`** scheduled task daemon (`kernel/src/task/artand.rs`, registered as protected system service `artan.svc.artand`).

---

## 1. Artan Script Language (`.artsc`)

`.artsc` scripts are UTF-8 plain text files with `#` comments and an optional `#!/System/artsc` header. Scripts run with hard safety bounds (`MAX_STEPS = 10_000`, `MAX_CALL_DEPTH = 16`) and pure checked `i64` arithmetic (zero floats, zero div-by-zero panics).

### Variables, Interpolation & Arithmetic
- **Assignment:** `set name = value` / `let name = value`, `unset name`
- **Quotes:** `'literal'` prevents expansion; `"..."` and unquoted tokens expand `$var`, `${var}`, `$((expr))`, and `$(cmd)`.
- **Built-in Variables:**
  - `$?` (last exit code), `$0` (script path), `$1`..`$9` (positional arguments), `$#` (arg count), `$@` (all args)
  - `$CWD`, `$USER`, `$HOME`, `$PATHS`, `$OS_VERSION`, `$UPTIME_MS`, `$DATE` (`YYYY-MM-DD`), `$TIME` (`HH:MM:SS`), `$THEME`
- **Integer Math:** `$((a + b * 2))` supporting `+`, `-`, `*`, `/`, `%`, unary `+`/`-`, and parentheses.
- **Command Substitution:** `set out = $(echo hello)` captures stdout (trimmed of trailing newline).

### Control Flow, Loops & Subroutines
```sh
#!/System/artsc
fn greet
    echo "Hello $1 from Artan OS $OS_VERSION!"
    return 0
end

set who = "$1"
if empty $who
    set who = "$USER"
end
greet $who

set total = 0
for i in 1..=5
    set total = $((total + i))
end
echo "Sum 1..=5 = $total (exit=$?)"
```

- **Conditionals (`if` / `elif` / `else` / `end`):** `exists <path>`, `isdir <path>`, `isfile <path>`, `empty <val>`, `nonempty <val>`, `<a> contains <b>`, `<a> eq <b>`, `<a> ne <b>`, integer `==`, `!=`, `<`, `<=`, `>`, `>=`, `not <cond>`, and `ok <cmd>`.
- **Loops:** `while <cond> ... end`, `for v in item1 item2 ... end`, `for i in 1..10 ... end` (exclusive) or `1..=10` (inclusive), `break`, `continue`.
- **Subroutines & Chaining:** `fn name ... end`, `return [code]`, `exit [code]`, plus `&&`, `||`, `;`, `|`, `>`, and `>>`.
- **Built-in Script Statements:** `echo`, `print`, `vars`, `source` / `.`, `sleep <ms>`, `read_file <path> into <var>`, `write_file <path> <text...>`, `notify <title> | <body...>`, plus direct dispatch to any Artan shell command.

### Interactive Terminal Scripting & 2-Column Help
The `.artsc` engine is integrated directly into the interactive **Terminal** session:
- **Persistent Session State:** `set`, `let`, `unset`, `vars`, `source <script>`, `$var` / `$((...))` / `$(...)` expansion, `&&` / `||` / `;` chaining, and `fn ... end` functions persist across prompts in Terminal.
- **Multi-Line Blocks:** Typing `if ...`, `for ...`, `while ...`, or `fn ...` switches the prompt to `... ` until the closing `end` (`Esc` or `Ctrl+C` cancels the pending block).
- **2-Column Overview & Dynamic Manifest Help:**
  - `help` or `?` prints a pixel-aligned **2-column** overview covering `[Artan Script (.artsc)]`, `[Apps ($PATHS)]` (dynamically discovered from installed `.artapp` manifests), `[Files & Storage]`, `[Paths, Jobs & Packages]`, `[Scripts ($PATHS)]`, `[Desktop & UI]`, `[System, Time & Security]`, and `[Hardware & Network]`.
  - Filter by topic: `help <script|core|fs|apps|ui|sys|hw>`.
  - Detailed help for any built-in command, installed `.artapp`, or `.artsc` script: `help <name>`, `? <name>`, `<name> help`, `<name> -?`, `<name> /?`, `<name> ?`, `<name> --help`, or `<name> -h`.
  - **App Manifest Help Fields:** Any `.artapp` package can declare `help_summary=`, `help_usage=`, `help_details=`, and `help_examples=` (`|`-delimited) in `app.manifest`. Newly installed apps automatically appear in `help` and launch by short name via `$PATHS` without kernel changes.
  - **Script Help Headers:** Any `.artsc` script in `$PATHS` can declare leading `# @help_summary:`, `# @help_usage:`, `# @help_details:`, and `# @help_examples:` (`|`-delimited) comment headers.

### Global `$PATHS` Resolution
- Default value: `/System/Apps;/Artan/Apps;/System/Scripts;/Artan/Users/<user>/Scripts` (semicolon-separated; supports `~`, `$HOME`, `$USER`).
- Inspect or modify via `paths [show | add <dir> | remove <dir> | set <dir1;dir2> | reset]` or `set PATHS = "$PATHS;/MyApps"` / `echo $PATHS` (`unset PATHS` resets to default).
- Typing any short command (e.g. `calculator`, `terminal`, `hello`, or a newly installed app/script) searches `$PATHS` in order for `.artapp`, `.artsc`, `.elf`, or installed package `entry` / short `id` names.

---

## 2. System Scripts & Desktop / Terminal Integration

Built-in scripts are staged into `/System/Scripts/` (and user scripts live in `/Artan/Users/<user>/Scripts/`):
- `/System/Scripts/listdir.artsc` — Directory listing script (`listdir [path]`)
- `/System/Scripts/sysinfo.artsc` — System inspection script (`sysinfo`, writes `/Data/Temp/last_sysinfo.txt`)
- `/System/Scripts/hello.artsc` — Reference `.artsc` feature showcase
- `/System/Scripts/cleanup_temp.artsc` — Sample scheduled maintenance script

Running `.artsc` files:
- **Terminal:** `artsc <script> [args...]`, `/path/to/script.artsc`, or short name resolved via `$PATHS` (`listdir /System`, `sysinfo`, `hello`). Dragging a `.artsc` file onto Terminal runs it immediately.
- **File Manager & Desktop:** `.artsc` files display the dedicated runnable script icon (`IconId::FileScript` / `file_script.png`) and update icons live whenever a file's extension changes during inline rename. Double-clicking a `.artsc` file executes it directly in **Terminal** (`terminal.artapp --run <path>`). The **Edit** context menu item appears exclusively for scripts (`.artsc`), shortcuts (`.artcut`), and text documents (opening in **Notepad**).

> Hardware Ring 3 fault isolation testing remains a dedicated native ELF64 diagnostic binary at [`apps/artan_crashtest/`](../../../apps/artan_crashtest/) (`/Artan/Apps/crashtest.artapp`).

---

## 3. Background Command Execution (`&`, `bg`, `jobs`)

Append `&` to any shell command or `.artsc` script (or prefix with `bg`) to execute it asynchronously on the preemptible `artan_bg_worker` kernel thread:

```text
sysinfo &                     # Starts background job #1
bg artsc /System/Scripts/hello.artsc Artan
jobs                          # Lists active & completed jobs with exit codes and elapsed ms
joblog 1                      # Prints captured stdout of job #1
jobkill 1                     # Cancels queued/running job #1
```

Completed jobs push a live summary (`[job #1] done (exit=0)`) to the console queue so open Terminal windows display completions without blocking input.

---

## 4. Scheduled Task Daemon (`artand`)

`artand` runs as protected system service **`artan.svc.artand`** (*Artan Task Scheduler (`artand`)*), configured in `/Data/System/artand.cfg` and logged to `/Data/Logs/System/artand.log`.

### Schedule Formats
- `@boot` — Runs once at daemon/session startup
- `@every <N>s|m|h` — Periodic interval (e.g. `@every 30m`)
- Standard 5-field cron (`min hour dom mon dow`, supporting `*`, `*/step`, `N`, `N-M`, `A,B`, evaluated against the real RTC clock)

### Management via Shell & System Monitor
```text
artand status                                       # Daemon state, PID & active task count
artand list                                         # List all configured tasks
artand add backup "@every 10m" /System/Scripts/sysinfo.artsc
artand add hourly "0 * * * *" /System/Scripts/cleanup_temp.artsc
artand enable temp_cleanup | artand disable temp_cleanup
artand run temp_cleanup                             # Trigger immediately
artand remove backup
artand log                                          # Show recent execution log entries
artand start | stop | restart                       # Service lifecycle control
```

`artan.svc.artand` is also listed in **System Monitor → Services**, where it can be started, stopped, or restarted with full `[SVC]` kill protection.
