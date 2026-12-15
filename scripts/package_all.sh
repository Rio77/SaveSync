#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RCLONE_VER="v1.69.1"
CACHE="$ROOT/build/rclone"
DIST="$ROOT/dist-release"
mkdir -p "$CACHE" "$DIST" "$ROOT/decky-plugin/bin" "$ROOT/decky-plugin/data"

download_rclone() {
  local plat="$1"
  local bin_name="$2"
  local url="https://downloads.rclone.org/${RCLONE_VER}/rclone-${RCLONE_VER}-${plat}.zip"
  local zip_path="$CACHE/rclone-${RCLONE_VER}-${plat}.zip"
  local out_bin="$CACHE/${plat}-${bin_name}"
  if [ ! -f "$out_bin" ]; then
    echo "Downloading rclone ($plat)..." >&2
    python3 - "$url" "$zip_path" "$bin_name" "$out_bin" <<'PY'
import sys, urllib.request, zipfile
from pathlib import Path

url, zip_path, bin_name, out_bin = sys.argv[1:]
req = urllib.request.Request(url, headers={"User-Agent": "SaveSync-Packager/1.0"})
with urllib.request.urlopen(req, timeout=120) as resp:
    Path(zip_path).write_bytes(resp.read())
with zipfile.ZipFile(zip_path) as zf:
    match = next(n for n in zf.namelist() if n.endswith("/" + bin_name) or n == bin_name)
    Path(out_bin).write_bytes(zf.read(match))
PY
    chmod 0755 "$out_bin"
  fi
  echo "$out_bin"
}

RCLONE_LINUX="$(download_rclone linux-amd64 rclone)"
RCLONE_WIN="$(download_rclone windows-amd64 rclone.exe)"

cp "$ROOT/target/release/savesync-core" "$ROOT/decky-plugin/bin/savesync-core"
chmod 0755 "$ROOT/decky-plugin/bin/savesync-core"
cp "$RCLONE_LINUX" "$ROOT/decky-plugin/bin/rclone"
chmod 0755 "$ROOT/decky-plugin/bin/rclone"
cp "$ROOT/data/save_manifest.json.gz" "$ROOT/decky-plugin/data/save_manifest.json.gz"

python3 - "$ROOT" "$RCLONE_WIN" <<'PY'
import re, sys, zipfile
from pathlib import Path

root = Path(sys.argv[1])
rclone_win = Path(sys.argv[2])
dist = root / "dist-release"

cargo_toml = (root / "Cargo.toml").read_text(encoding="utf-8")
ver_match = re.search(r'^version\s*=\s*"([^"]+)"', cargo_toml, re.M)
if not ver_match:
    raise SystemExit("Could not parse version from Cargo.toml")
version = ver_match.group(1)

# 1. Decky Loader plugin ZIP
decky_zip = dist / f"SaveSync-Decky-v{version}.zip"
decky_zip.unlink(missing_ok=True)
decky_dir = root / "decky-plugin"
decky_files = [
    ("plugin.json", 0o644),
    ("package.json", 0o644),
    ("main.py", 0o644),
    ("dist/index.js", 0o644),
    ("bin/savesync-core", 0o755),
    ("bin/rclone", 0o755),
    ("data/save_manifest.json.gz", 0o644),
]
with zipfile.ZipFile(decky_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
    for rel, mode in decky_files:
        src = decky_dir / rel
        if not src.is_file():
            raise SystemExit(f"Missing decky file: {src}")
        zi = zipfile.ZipInfo.from_file(src, arcname=f"SaveSync/{rel}")
        zi.create_system = 3
        zi.external_attr = ((0o100000 | mode) & 0xFFFF) << 16
        zf.writestr(zi, src.read_bytes())
    for extra in ("README.md", "README.es.md", "LICENSE"):
        src = root / extra
        zi = zipfile.ZipInfo.from_file(src, arcname=f"SaveSync/{extra}")
        zi.create_system = 3
        zi.external_attr = ((0o100000 | 0o644) & 0xFFFF) << 16
        zf.writestr(zi, src.read_bytes())

print(f"Built {decky_zip} ({decky_zip.stat().st_size} bytes)")

# 2. Windows x64 portable ZIP (when savesync.exe was built)
win_exe = root / "target/x86_64-pc-windows-gnu/release/savesync.exe"
if win_exe.is_file():
    win_zip = dist / f"SaveSync-Windows-x64-v{version}.zip"
    win_zip.unlink(missing_ok=True)
    with zipfile.ZipFile(win_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        zf.write(win_exe, "SaveSync/savesync.exe")
        zf.write(rclone_win, "SaveSync/rclone.exe")
        zf.write(root / "data/save_manifest.json.gz", "SaveSync/data/save_manifest.json.gz")
        for extra in ("README.md", "README.es.md", "LICENSE"):
            zf.write(root / extra, f"SaveSync/{extra}")
    print(f"Built {win_zip} ({win_zip.stat().st_size} bytes)")
else:
    print("[WARN] Windows savesync.exe not present; skipped Windows ZIP.", file=sys.stderr)
PY
