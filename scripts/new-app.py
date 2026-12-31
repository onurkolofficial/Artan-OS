#!/usr/bin/env python3
"""Cross-platform Artan MVC application template generator CLI (`scripts/new-app.py`).

Thin entrypoint delegating to ``scripts/lib/new_app.py``.
"""

from __future__ import annotations

from pathlib import Path
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lib import new_app  # noqa: E402


if __name__ == "__main__":
    sys.exit(new_app.main())
