#!/usr/bin/env sh
# POSIX shell launcher for Artan OS (Linux, macOS, WSL, Git Bash).
# Delegates to the zero-dependency Python 3 builder (`scripts/build.py`).
set -eu

SCRIPT_DIR="$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)"

find_python3() {
    for cand in python3 python; do
        if command -v "$cand" >/dev/null 2>&1; then
            if "$cand" -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >/dev/null 2>&1; then
                printf '%s\n' "$cand"
                return 0
            fi
        fi
    done
    return 1
}

if ! PYTHON_BIN="$(find_python3)"; then
    printf '[Artan OS] ERROR: Python 3.8+ is required to run scripts/build.sh.\n' >&2
    exit 1
fi

exec "$PYTHON_BIN" "$SCRIPT_DIR/build.py" "$@"
