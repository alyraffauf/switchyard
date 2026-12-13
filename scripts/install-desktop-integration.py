#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Compatibility entry point for checkouts using the original script path."""

from pathlib import Path
from runpy import run_path

if __name__ == "__main__":
    run_path(
        str(Path(__file__).resolve().parents[1] / "browser-setup/main.py"),
        run_name="__main__",
    )
