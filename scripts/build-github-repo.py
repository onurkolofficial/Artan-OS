#!/usr/bin/env python3
"""Zero-dependency static GitHub Pages generator & validator CLI for Artan OS Store and OTA Updates.

Thin entrypoint delegating to ``scripts/lib/github_repo.py``.
"""

from __future__ import annotations

from pathlib import Path
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lib import github_repo  # noqa: E402


if __name__ == "__main__":
    raise SystemExit(github_repo.main())
