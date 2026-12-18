<p align="center">
  <img src="assets/steamdeck-sync-logo.png" width="220" alt="SaveSync icon" />
</p>

<p align="center">
  <a href="https://ko-fi.com/C0C81CJ3BJ">
    <img src="https://img.shields.io/badge/♥%20Ko--fi-Support%20project-5667f1?style=flat"
         alt="Support me on Ko-fi">
  </a>
</p>

# SaveSync

> 🌐 **[Leer en Español](README.es.md)**

On-demand cross-platform game save synchronizer written in Rust for **Steam Deck (Decky Loader plugin)** and **Windows PC (`savesync.exe`)**, powered by your personal **Microsoft OneDrive**.

No central server, no account database, no background polling — your saves go directly from your devices to your own OneDrive.

Decky shows preparation, upload, download and verification in the header and game row. Open **Account → Recent activity** on either device to view the last 100 local operations. Checks without changes stay silent.

<p align="center">
  <a href="docs/screenshots/windows.png"><img src="docs/screenshots/windows.png" width="64%" alt="Windows library and save status"></a>
  <a href="docs/screenshots/games.svg"><img src="docs/screenshots/games.svg" width="22%" alt="Steam Deck games and pending uploads"></a>
</p>

<details>
  <summary>More on Steam Deck · Uploads, OneDrive storage and auto-sync</summary>

<p align="center">
  <a href="docs/screenshots/upload.svg"><img src="docs/screenshots/upload.svg" width="27%" alt="Save upload in progress"></a>
  <a href="docs/screenshots/cloud.svg"><img src="docs/screenshots/cloud.svg" width="27%" alt="OneDrive storage by game"></a>
  <a href="docs/screenshots/account.svg"><img src="docs/screenshots/account.svg" width="27%" alt="Automatic sync and game folders"></a>
</p>
</details>

## Optional automatic sync

In **Account**, enable automatic sync for favorites or all games. Exclude individual games from **···** without affecting manual sync. Choose startup, manual refresh and upload on recognized game exit independently. Both sides changed or different copies without history require manual review.

On Windows, starting at sign-in, starting in the tray and closing to the tray are independent options. Leave SaveSync open or in the tray to detect exits. Deck exit detection depends on Steam notifications. Open SaveSync and check status before playing on a different device or suspending. Game launch does not wait for downloads. Preferences are device-local and automation is off by default.

## Key Features

- **Content-based sync** compares SHA-256 hashes of local and cloud files against the last successful sync on this device. Each row shows which device uploaded the cloud copy and how long ago.
- **Non-Blocking Serial Queue:** Queue multiple games at once or pin **Favorites ★** (`Sync ★`) without freezing the UI (`Hide` / `Favorite` / `Rename` remain instant).
- **Atomic Local Backup & Restore:** Creates and verifies a compressed backup before replacing any local save (customizable backup folder on both PC and Deck), keeping 1 backup slot per game with 1-click **Restore Backup**.
- **Automatic Discovery (Steam & Non-Steam):** Resolves Steam, Proton prefixes, and custom game folders using an embedded save-path manifest plus heuristics, alongside manual folder selection and custom game entries.
- **Game Covers & Custom Names:** Automatically loads local Steam artwork and fetches missing covers, with per-game **Rename** support.
- **Running Game Guard (Deck & Windows):** Detects currently running games and warns/skips overwrites while a game is open.
- **OneDrive Config Backup:** Profiles include paths for reference. Only favorites, hidden games and custom names are restored. Paths and custom games stay local.
- **OneDrive Storage Manager & Quick Access:** Displays overall OneDrive quota vs. SaveSync usage, deletes individual cloud saves, and pins SaveSync directly in Steam's Quick Access bar (`···`).

## Status and file selection

When only one copy changes, SaveSync suggests **Upload** or **Download**. Automatic sync skips games when both copies changed or when they differ without shared history. Use **···** to force a direction or restore the local backup. An unavailable cloud also shows **Unverified**. Refresh before deciding.

Update both devices to 1.4.0 or later before using file selection. Earlier versions can replace the entire folder when downloading a partial snapshot.

1. Choose the same folder level on both devices. Absolute paths can differ.
2. Open **··· → Files to sync**, turn off **Entire folder**, check the files and save. With SaveGames as the root, two files under Book arrive as `Book/one.sav` and `Book/two.sav`. With Book as the root on both devices they arrive directly in Book.
3. Upload from the device with the save you want to keep. If the cloud already holds a different copy and there is no shared history, use **Force Upload**. Downloads leave unselected files such as local settings intact. Local backups still include the full save.
4. A device without its own list adopts the selection on download. Different lists download only files in common. Keep both lists aligned and check new slots as they appear. The default is to sync the entire folder.

## Choosing a save folder

On Windows, SaveSync searches Documents and the OneDrive folders `Documentos/My Games` and `Documents/My Games`. Manual paths take precedence. For Dragon Quest VII Reimagined choose `release/Saved/SaveGames` to include the `Book` subfolder.

On Steam Deck, if a save path is missing, the folder picker opens at the game's `steamapps/compatdata/<id>/pfx` when available. Navigate to the actual save folder before confirming. If the game has yet to create its prefix, launch it once and rescan.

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

## Eden on Windows and Steam Deck

1. Save once in Eden, exit the emulator, then choose **Refresh** and **Eden** in SaveSync.
2. Check the title and folder. If multiple accounts are detected, choose the title folder under the intended account. Its final component must match the 16-character title ID.
3. Upload on the source machine. On the other device, close Eden and refresh before downloading. The two devices can use different local profiles.

SaveSync checks local NAND saves and Eden's title cache. Unknown names appear as IDs and can be renamed without affecting pairing. Only the title folder or your selected files are transferred. General settings, ROMs, keys and other games are excluded.

Transfers are blocked while Eden is detected running. Sync on exit depends on detecting Eden on Windows or receiving a matching Steam shortcut exit event on Deck. Otherwise use **Refresh**. Portable installations outside standard locations may need manual setup.

Eden · [TitleDB](https://github.com/blawar/titledb) · US.en.json → data/eden-names.tsv.gz (ID + title).

## Emulator preview in 1.6.0

Each detected emulator has a platform filter. SaveSync checks conventional user locations for Yuzu, Ryujinx (ExtraData0 with data in folder 0), PPSSPP, RPCS3, Vita3K, Cemu, Citra, Azahar, RetroArch, mGBA, melonDS, PCSX2, DuckStation and Dolphin. Portable, linked and custom layouts may require additional support.

Create matching cards on both devices using the same emulator, format and filename. A download or backup restore replaces **every save on that card**. Other cards are untouched. Check the filename, since numbering follows local order. Contents are a best-effort read-only preview and may show identifiers. Exit the emulator before syncing. Test with copies and favorites first. Steam Deck exit events require a matched Steam shortcut.

On Windows the bottom bar and Settings share one automatic sync switch. With periodic checks enabled, the open library checks saves every minute. Pausing, exclusions and favorites still apply. Closing the window stops periodic comparisons while the optional tray exit watcher remains available.

## SteamGridDB

In Change cover, open SteamGridDB and save your [personal API key](https://www.steamgriddb.com/profile/preferences/api) on each device. The key is stored locally as plain text in steamgriddb.key, outside configuration backups. Steam and Lutris remain available without a key.
