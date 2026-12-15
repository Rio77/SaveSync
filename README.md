<p align="center">
  <img src="assets/icon_256.png" width="96" alt="SaveSync icon" />
</p>

# SaveSync

> 🌐 **[Leer en Español](README.es.md)**

On-demand cross-platform game save synchronizer written in Rust for **Steam Deck (Decky Loader plugin)** and **Windows PC (`savesync.exe`)**, powered by your personal **Microsoft OneDrive**.

No central server, no account database, no background polling — your saves go directly from your devices to your own OneDrive.

## Key Features

- **Smart On-Demand Sync (`Sync`, `Sync All`, `Sync ★`):** Computes a deterministic SHA-256 content hash per save folder. Identical saves are skipped; differing saves automatically select the newest version (newest-mtime wins, with optional force upload/download).
- **Non-Blocking Serial Queue:** Queue multiple games at once or pin **Favorites ★** (`Sync ★`) without freezing the UI (`Hide` / `Favorite` / `Rename` remain instant).
- **Atomic Local Backup & Restore:** Creates and verifies a compressed backup before replacing any local save (customizable backup folder on both PC and Deck), keeping 1 backup slot per game with 1-click **Restore Backup**.
- **Automatic Discovery (Steam & Non-Steam):** Resolves Steam, Proton prefixes, and custom game folders using an embedded save-path manifest plus heuristics, alongside manual folder selection and custom game entries.
- **Game Covers & Custom Names:** Automatically loads local Steam artwork and fetches missing covers, with per-game **Rename** support.
- **Running Game Guard (Deck & Windows):** Detects currently running games and warns/skips overwrites while a game is open.
- **OneDrive Config Backup:** Saves and restores your manual paths, game folders, favorites, hidden games, and custom names in OneDrive (never uploads OAuth tokens, and protects OS paths when switching between Windows and SteamOS).
- **OneDrive Storage Manager & Quick Access:** Displays overall OneDrive quota vs. SaveSync usage, deletes individual cloud saves, and pins SaveSync directly in Steam's Quick Access bar (`···`).

## Installation

### Steam Deck (Decky Loader)
1. Download `SaveSync-Decky-vX.Y.Z.zip` from Releases.
2. Enable **Developer Mode** in Decky Loader settings and install the plugin from ZIP (or extract `SaveSync/` into `~/homebrew/plugins/`).
3. Open the **Account** tab to sign in to your personal Microsoft OneDrive account (Desktop Mode is recommended for the first OAuth sign-in).

### Windows x64
1. Download `SaveSync-Windows-x64-vX.Y.Z.zip` from Releases.
2. Extract `SaveSync/` anywhere (keep `savesync.exe`, `rclone.exe`, and `data/` together) and run `savesync.exe`.
3. Sign in once under **Account → Connect Microsoft OneDrive**.

## Security & Privacy

- OAuth tokens are stored exclusively locally per device (`~/.config/SaveSync/rclone/` on Linux with `0o700`/`0o600`, `%LOCALAPPDATA%\SaveSync\rclone\` on Windows) and are never uploaded in config backups.
- Path traversal (`..`) and symlinks/reparse points are rejected during both archive scanning and extraction, with staging + atomic rename swaps on restore.
- All external processes (`rclone`, `savesync-core`) execute directly with explicit argument arrays (`shell=False`).

## Building from Source

- **Core + Steam Deck CLI (`linux`):** `cargo build --release -p savesync-deck-cli`
- **Windows GUI (`x86_64`):** `cargo build --release -p savesync-win` (or run `scripts/build_windows.ps1`)
- **Decky UI:** `cd decky-plugin && npm install && npm run build`
- **Full Release Packages:** `bash scripts/package_all.sh`
