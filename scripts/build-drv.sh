#!/usr/bin/env sh
# POSIX shell launcher for packing a single Artan OS Ring 3 *.artdrv driver package.
# Delegates to the zero-dependency Python 3 Driver SDK packager (`scripts/build-drv.py`).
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
    printf '[Artan Driver SDK] ERROR: Python 3.8+ is required to run scripts/build-drv.sh.\n' >&2
    exit 1
fi

exec "$PYTHON_BIN" "$SCRIPT_DIR/build-drv.py" "$@"
