#!/usr/bin/env python3
"""Call this checkout the next version, for a second installer to upgrade to."""

import json
import re
from pathlib import Path

app = Path(__file__).resolve().parents[2] / "apps/nissewyn/src-tauri"
now = json.loads((app / "tauri.conf.json").read_text("utf-8"))["version"]
major, minor, patch = now.split(".")
after = f"{major}.{minor}.{int(patch) + 1}"
for name, before in (
    ("tauri.conf.json", rf'("version": "){re.escape(now)}"'),
    ("Cargo.toml", rf'(^version = "){re.escape(now)}"'),
    ("Cargo.lock", rf'(name = "nissewyn"\r?\nversion = "){re.escape(now)}"'),
):
    file = app / name
    text = file.read_bytes().decode("utf-8")
    changed, times = re.subn(before, lambda m: f'{m.group(1)}{after}"', text, count=1, flags=re.M)
    assert times == 1, name
    file.write_bytes(changed.encode("utf-8"))
print(f"{now} -> {after}")
