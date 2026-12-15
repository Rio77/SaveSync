#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
args=(--linux target/release/savesync-core)
win=target/x86_64-pc-windows-gnu/release/savesync.exe
if [[ -f "$win" ]]; then
  args+=(--windows "$win")
fi
python3 scripts/package.py "${args[@]}"
