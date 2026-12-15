#!/usr/bin/env python3
"""Download Ludusavi/PCGamingWiki manifest and compile a compact save-path index."""
from __future__ import annotations

import gzip
import json
from pathlib import Path
import re
import sys
import urllib.request
import yaml

MANIFEST_URL = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml"
CACHE_YAML = Path("/tmp/ludusavi-manifest.yaml")
OUT_PATH = Path(__file__).resolve().parents[1] / "data" / "save_manifest.json.gz"


def normalize_title(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "", name.lower())


def is_save_entry(meta: dict) -> bool:
    tags = meta.get("tags")
    if not tags:
        return True
    lowered = {str(t).lower() for t in tags}
    return "save" in lowered


def matches_os(when: list | None, target_os: str) -> bool:
    if not when:
        return True
    for cond in when:
        if not isinstance(cond, dict):
            continue
        os_name = str(cond.get("os") or "").lower()
        if not os_name or os_name == target_os:
            return True
    return False


def main() -> int:
    if not CACHE_YAML.is_file() or CACHE_YAML.stat().st_size < 1_000_000:
        print(f"Downloading {MANIFEST_URL}...", file=sys.stderr)
        urllib.request.urlretrieve(MANIFEST_URL, CACHE_YAML)
    print(f"Parsing {CACHE_YAML}...", file=sys.stderr)
    raw = yaml.load(CACHE_YAML.read_text(encoding="utf-8"), Loader=yaml.CSafeLoader)

    by_steam_id: dict[str, dict] = {}
    by_title: dict[str, str] = {}

    for title, data in raw.items():
        if not isinstance(data, dict):
            continue
        files = data.get("files")
        if not isinstance(files, dict) or not files:
            continue

        win_paths: list[str] = []
        linux_paths: list[str] = []
        seen_win: set[str] = set()
        seen_linux: set[str] = set()

        for path_tmpl, meta in files.items():
            if not isinstance(path_tmpl, str) or not isinstance(meta, dict):
                continue
            if not is_save_entry(meta):
                continue
            when = meta.get("when") if isinstance(meta.get("when"), list) else None
            clean = path_tmpl.strip()
            if not clean:
                continue
            if matches_os(when, "windows") and clean not in seen_win:
                seen_win.add(clean)
                win_paths.append(clean)
            if matches_os(when, "linux") and clean not in seen_linux:
                seen_linux.add(clean)
                linux_paths.append(clean)

        if not win_paths and not linux_paths:
            continue

        steam_obj = data.get("steam")
        steam_id = None
        if isinstance(steam_obj, dict) and steam_obj.get("id"):
            try:
                steam_id = str(int(steam_obj["id"]))
            except (TypeError, ValueError):
                steam_id = None

        entry = {
            "name": str(title),
            "win": win_paths[:12],
            "linux": linux_paths[:12],
        }
        if steam_id:
            by_steam_id[steam_id] = entry
        else:
            norm = normalize_title(str(title))
            if norm and norm not in by_title:
                by_title[norm] = json.dumps(entry, ensure_ascii=False, separators=(",", ":"))

    # Keep title fallback compact as decoded dicts only for top/non-steam entries without bloating RAM
    title_entries: dict[str, dict] = {}
    for k, v in by_title.items():
        title_entries[k] = json.loads(v)

    payload = {
        "version": 1,
        "by_steam_id": by_steam_id,
        "by_title": title_entries,
    }
    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    raw_json = json.dumps(payload, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    with gzip.open(OUT_PATH, "wb", compresslevel=6) as gz:
        gz.write(raw_json)
    print(
        f"Built {OUT_PATH} ({OUT_PATH.stat().st_size} bytes gzipped; "
        f"{len(by_steam_id)} Steam IDs, {len(title_entries)} title fallbacks)",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
