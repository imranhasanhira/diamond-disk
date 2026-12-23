#!/usr/bin/env python3
"""Cross-platform UI screen parity checker.

macOS is the source of truth:
  - Sidebar screens from `mac-app/Sources/DiamondDisk/State/CareStore.swift` (`enum SidebarSection`)
  - Visualizations from `mac-app/Sources/DiamondDisk/App/Preferences.swift` (`enum VisualizationKind`)

Every entry requires ALL listed markers (both the user-facing navigation label AND the
UI screen renderer symbol) inside UI-only source files. Backend hooks (`linux-app/src/care.rs`,
`windows-app/DiamondDisk.Core/*`, etc.) are explicitly excluded so a core API binding can
never satisfy a missing UI screen.
"""

from __future__ import annotations

import glob
import json
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = ROOT / "parity" / "screens.json"
CARE_STORE_PATH = ROOT / "mac-app" / "Sources" / "DiamondDisk" / "State" / "CareStore.swift"
PREFS_PATH = ROOT / "mac-app" / "Sources" / "DiamondDisk" / "App" / "Preferences.swift"


def extract_swift_enum_cases(path: Path, enum_name: str) -> list[tuple[str, str]]:
    text = path.read_text(encoding="utf-8")
    m = re.search(rf"public\s+enum\s+{re.escape(enum_name)}\s*:\s*String[^{{]*\{{(.*?)\n\}}", text, re.S)
    if not m:
        raise RuntimeError(f"Could not find `enum {enum_name}` in {path}")
    body = m.group(1)
    return re.findall(r'case\s+(\w+)\s*=\s*"([^"]+)"', body)


def collect_text(patterns: list[str], excludes: list[str]) -> str:
    parts: list[str] = []
    seen: set[str] = set()
    for pat in patterns:
        for hit in glob.glob(str(ROOT / pat), recursive=True):
            rel = os.path.relpath(hit, ROOT).replace(os.sep, "/")
            if rel in seen or not os.path.isfile(hit):
                continue
            if any(rel.startswith(ex) or ex in rel for ex in excludes):
                continue
            seen.add(rel)
            try:
                parts.append(Path(hit).read_text(encoding="utf-8", errors="ignore"))
            except OSError:
                continue
    return "\n".join(parts)


def missing_markers(haystack: str, markers: list[str]) -> list[str]:
    return [marker for marker in markers if marker not in haystack]


def main() -> int:
    if not MANIFEST_PATH.exists():
        print(f"FAIL: Missing manifest {MANIFEST_PATH}", file=sys.stderr)
        return 1

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    rules = manifest["rules"]

    # 1. Verify manifest covers every Mac SidebarSection & VisualizationKind
    mac_sidebar = extract_swift_enum_cases(CARE_STORE_PATH, "SidebarSection")
    mac_viz = extract_swift_enum_cases(PREFS_PATH, "VisualizationKind")

    manifest_sidebar_ids = {s["macos_enum"] for s in manifest["sidebar_screens"]}
    manifest_viz_ids = {v["macos_enum"] for v in manifest["visualizations"]}

    errors: list[str] = []
    for case_id, raw_name in mac_sidebar:
        if case_id not in manifest_sidebar_ids:
            errors.append(f"Mac SidebarSection `{case_id}` (\"{raw_name}\") is missing from parity/screens.json")
    for case_id, raw_name in mac_viz:
        if case_id not in manifest_viz_ids:
            errors.append(f"Mac VisualizationKind `{case_id}` (\"{raw_name}\") is missing from parity/screens.json")

    # 2. Load UI-only source text (backend hooks explicitly excluded)
    mac_text = collect_text(rules["macos_ui_globs"], [])
    win_text = collect_text(rules["windows_ui_globs"], rules["windows_exclude"])
    lin_text = collect_text(rules["linux_ui_globs"], rules["linux_exclude"])

    rows: list[tuple[str, str, bool, bool, bool]] = []
    all_entries = [
        ("screen", s) for s in manifest["sidebar_screens"]
    ] + [
        ("viz", v) for v in manifest["visualizations"]
    ] + [
        ("chrome", c) for c in manifest["shared_chrome"]
    ]

    for kind, item in all_entries:
        name = item["name"]
        miss_mac = missing_markers(mac_text, item["macos_markers"])
        miss_win = missing_markers(win_text, item["windows_markers"])
        miss_lin = missing_markers(lin_text, item["linux_markers"])
        rows.append((kind, name, not miss_mac, not miss_win, not miss_lin))
        if miss_mac:
            errors.append(f"macOS UI missing `{name}` (missing: {miss_mac})")
        if miss_win:
            errors.append(f"Windows UI missing `{name}` (missing: {miss_win})")
        if miss_lin:
            errors.append(f"Linux UI missing `{name}` (missing: {miss_lin})")

    print(f"{'KIND':<8} {'NAME':<22} {'MAC':<6} {'WIN':<6} {'LINUX':<6}")
    print("-" * 52)
    for kind, name, ok_mac, ok_win, ok_lin in rows:
        print(
            f"{kind:<8} {name:<22} "
            f"{'PASS' if ok_mac else 'MISS':<6} "
            f"{'PASS' if ok_win else 'MISS':<6} "
            f"{'PASS' if ok_lin else 'MISS':<6}"
        )

    if errors:
        print("\nSCREEN PARITY FAILED:")
        for err in errors:
            print(f"  - {err}")
        print(
            "\nNote: Every screen requires BOTH its navigation label AND UI renderer symbol.\n"
            "Backend APIs (`care.rs`, `ScannerNative.cs`) do not satisfy screen parity."
        )
        return 1

    print("\nSCREEN PARITY PASSED: all macOS screens, visualizations, and shared chrome exist on Windows and Linux.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
