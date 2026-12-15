"""SaveSync Decky Loader backend bridge invoking the Rust savesync-core binary."""
from __future__ import annotations

import asyncio
import base64
import json
import os
from pathlib import Path
try:
    import pwd
except ImportError:  # pragma: no cover
    pwd = None  # type: ignore[assignment]
import subprocess
import sys
import threading
from typing import Any

PLUGIN_DIR = Path(__file__).resolve().parent

try:
    import decky  # type: ignore
except ImportError:  # pragma: no cover
    class _FallbackLogger:
        def info(self, msg: str) -> None: print(f"[INFO] {msg}", flush=True)
        def warning(self, msg: str) -> None: print(f"[WARN] {msg}", flush=True)
        def error(self, msg: str) -> None: print(f"[ERROR] {msg}", flush=True)

    class _FallbackDecky:
        DECKY_PLUGIN_DIR = str(PLUGIN_DIR)
        DECKY_PLUGIN_SETTINGS_DIR = str(PLUGIN_DIR / "settings-local")
        logger = _FallbackLogger()

    decky = _FallbackDecky()


def _deck_user_info() -> tuple[str, int, int]:
    if pwd is not None and hasattr(pwd, "getpwnam"):
        try:
            pw = pwd.getpwnam("deck")
            return pw.pw_dir, pw.pw_uid, pw.pw_gid
        except KeyError:
            pass
    home = os.path.expanduser("~")
    if not home or home == "~":
        home = "/home/deck"
    return home, 1000, 1000


def _chown_tree(root: Path, uid: int, gid: int) -> None:
    if getattr(os, "geteuid", lambda: 1000)() != 0 or not root.exists():
        return
    try:
        os.chown(root, uid, gid)
    except OSError:
        pass
    for dirpath, dirnames, filenames in os.walk(root):
        for name in dirnames + filenames:
            p = Path(dirpath) / name
            try:
                if not p.is_symlink():
                    os.chown(p, uid, gid)
            except OSError:
                pass


class Plugin:
    """Decky Loader plugin delegating all save & OneDrive operations to Rust."""

    def __init__(self) -> None:
        self._sync_lock = threading.Lock()
        self._cfg_lock = threading.Lock()
        self._auth_proc: subprocess.Popen[str] | None = None
        self._auth_lock = threading.Lock()
        self._settings_file = Path(decky.DECKY_PLUGIN_SETTINGS_DIR) / "ui_settings.json"

    def _core_bin(self) -> Path:
        return Path(decky.DECKY_PLUGIN_DIR) / "bin" / "savesync-core"

    def _rclone_bin(self) -> Path:
        return Path(decky.DECKY_PLUGIN_DIR) / "bin" / "rclone"

    def _manifest_path(self) -> Path:
        return Path(decky.DECKY_PLUGIN_DIR) / "data" / "save_manifest.json.gz"

    def _env_and_paths(self) -> tuple[dict[str, str], Path, int, int]:
        deck_home, uid, gid = _deck_user_info()
        data_dir = Path(deck_home) / ".config" / "SaveSync"
        data_dir.mkdir(parents=True, exist_ok=True)
        _chown_tree(data_dir, uid, gid)

        env = dict(os.environ)
        env["HOME"] = deck_home
        env["XDG_CONFIG_HOME"] = str(Path(deck_home) / ".config")
        env["SAVESYNC_DATA_DIR"] = str(data_dir)
        rclone = self._rclone_bin()
        if rclone.is_file():
            env["SAVESYNC_RCLONE_BIN"] = str(rclone)
        manifest = self._manifest_path()
        if manifest.is_file():
            env["SAVESYNC_MANIFEST_PATH"] = str(manifest)
        return env, data_dir, uid, gid

    def _run_core(
        self,
        *args: str,
        chown_path: str | None = None,
        timeout: int = 120,
        lock_kind: str | None = None,
    ) -> Any:
        core = self._core_bin()
        if not core.is_file():
            raise RuntimeError(f"Rust binary not found: {core}")
        env, data_dir, uid, gid = self._env_and_paths()
        lock = (
            self._sync_lock
            if lock_kind == "sync"
            else self._cfg_lock
            if lock_kind == "cfg"
            else None
        )
        if lock is not None:
            with lock:
                proc = subprocess.run(
                    [str(core), *args],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=timeout,
                    check=False,
                )
                _chown_tree(data_dir, uid, gid)
                if chown_path:
                    _chown_tree(Path(chown_path), uid, gid)
        else:
            proc = subprocess.run(
                [str(core), *args],
                env=env,
                capture_output=True,
                text=True,
                timeout=timeout,
                check=False,
            )
            if chown_path:
                _chown_tree(Path(chown_path), uid, gid)
        if proc.returncode != 0:
            err_msg = (proc.stderr or "").strip()
            try:
                parsed = json.loads(err_msg)
                if isinstance(parsed, dict) and parsed.get("error"):
                    err_msg = str(parsed["error"])
            except ValueError:
                pass
            raise RuntimeError(err_msg or f"savesync-core failed (code {proc.returncode})")
        out = (proc.stdout or "").strip()
        return json.loads(out) if out else {}

    def _load_ui_settings(self) -> dict[str, Any]:
        if not self._settings_file.is_file():
            return {"sidebar_shortcut": False}
        try:
            raw = json.loads(self._settings_file.read_text(encoding="utf-8"))
            return {"sidebar_shortcut": bool(raw.get("sidebar_shortcut", False))}
        except (OSError, ValueError):
            return {"sidebar_shortcut": False}

    def _save_ui_settings(self, patch: dict[str, Any]) -> dict[str, Any]:
        cur = self._load_ui_settings()
        if isinstance(patch, dict) and "sidebar_shortcut" in patch:
            cur["sidebar_shortcut"] = bool(patch["sidebar_shortcut"])
        self._settings_file.parent.mkdir(parents=True, exist_ok=True)
        self._settings_file.write_text(json.dumps(cur, indent=2) + "\n", encoding="utf-8")
        return cur

    async def _main(self) -> None:
        decky.logger.info("SaveSync initialized")

    async def _unload(self) -> None:
        with self._auth_lock:
            if self._auth_proc is not None and self._auth_proc.poll() is None:
                try:
                    self._auth_proc.terminate()
                    self._auth_proc.wait(timeout=2)
                except (OSError, subprocess.TimeoutExpired):
                    self._auth_proc.kill()
                self._auth_proc = None
        decky.logger.info("SaveSync unloaded")

    async def get_ui_settings(self) -> dict[str, Any]:
        return self._load_ui_settings()

    async def save_ui_settings(self, patch: dict[str, Any]) -> dict[str, Any]:
        return self._save_ui_settings(patch)

    async def get_status(self) -> dict[str, Any]:
        st = await asyncio.to_thread(self._run_core, "status", timeout=20)
        with self._auth_lock:
            running = self._auth_proc is not None and self._auth_proc.poll() is None
            if not running and self._auth_proc is not None:
                self._auth_proc = None
        st["auth_in_progress"] = bool(running or st.get("auth_in_progress"))
        return st

    async def start_auth(self) -> dict[str, Any]:
        core = self._core_bin()
        if not core.is_file():
            raise RuntimeError(f"Rust binary not found: {core}")
        env, data_dir, uid, gid = self._env_and_paths()
        with self._auth_lock:
            if self._auth_proc is not None and self._auth_proc.poll() is None:
                return {"started": True}
            self._run_core("clear-auth-files", timeout=10)
            self._auth_proc = subprocess.Popen(
                [str(core), "auth"],
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                text=True,
            )
            _chown_tree(data_dir, uid, gid)
        return {"started": True}

    async def cancel_auth(self) -> dict[str, Any]:
        with self._auth_lock:
            if self._auth_proc is not None and self._auth_proc.poll() is None:
                try:
                    self._auth_proc.terminate()
                    self._auth_proc.wait(timeout=2)
                except (OSError, subprocess.TimeoutExpired):
                    self._auth_proc.kill()
                self._auth_proc = None
        await asyncio.to_thread(self._run_core, "clear-auth-files", timeout=10)
        return {"cancelled": True}

    async def disconnect(self) -> dict[str, Any]:
        await self.cancel_auth()
        return await asyncio.to_thread(self._run_core, "disconnect", timeout=20)

    async def scan_games(self) -> list[dict[str, Any]]:
        return await asyncio.to_thread(self._run_core, "scan", timeout=60)

    async def sync_game(
        self,
        game_id: str,
        mode: str = "auto",
        save_path: str | None = None,
        game_name: str | None = None,
    ) -> dict[str, Any]:
        args = ["sync", "--game", str(game_id), "--mode", str(mode or "auto")]
        if save_path and save_path.strip():
            args.extend(["--save-path", save_path.strip()])
        if game_name and game_name.strip():
            args.extend(["--name", game_name.strip()])
        return await asyncio.to_thread(
            self._run_core,
            *args,
            chown_path=save_path,
            timeout=180,
            lock_kind="sync",
        )

    async def sync_all(self, favorites_only: bool = False) -> dict[str, Any]:
        args = ["sync-all"]
        if favorites_only:
            args.append("--favorites-only")
        return await asyncio.to_thread(self._run_core, *args, timeout=300, lock_kind="sync")

    async def restore_backup(
        self,
        game_id: str,
        save_path: str | None = None,
        game_name: str | None = None,
    ) -> dict[str, Any]:
        args = ["restore-backup", "--game", str(game_id)]
        if save_path and save_path.strip():
            args.extend(["--save-path", save_path.strip()])
        if game_name and game_name.strip():
            args.extend(["--name", game_name.strip()])
        return await asyncio.to_thread(
            self._run_core,
            *args,
            chown_path=save_path,
            timeout=120,
            lock_kind="sync",
        )

    async def delete_local_backup(self, game_id: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "delete-backup",
            "--game",
            str(game_id),
            timeout=30,
            lock_kind="cfg",
        )

    async def get_cloud_storage(self) -> dict[str, Any]:
        return await asyncio.to_thread(self._run_core, "cloud-storage", timeout=60)

    async def delete_cloud_game(self, game_id: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "delete-cloud",
            "--game",
            str(game_id),
            timeout=60,
            lock_kind="sync",
        )

    async def set_manual_path(self, game_id: str, save_path: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "set-path",
            "--game",
            str(game_id),
            "--path",
            str(save_path),
            timeout=20,
            lock_kind="cfg",
        )

    async def clear_manual_path(self, game_id: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "clear-path",
            "--game",
            str(game_id),
            timeout=20,
            lock_kind="cfg",
        )

    async def add_custom_game(self, name: str, save_path: str = "", cloud_id: str = "") -> dict[str, Any]:
        args = ["add-custom", "--name", str(name)]
        if save_path and save_path.strip():
            args.extend(["--path", str(save_path).strip()])
        if cloud_id.strip():
            args.extend(["--id", cloud_id.strip()])
        return await asyncio.to_thread(self._run_core, *args, timeout=20, lock_kind="cfg")

    def _cover_to_data_url(self, path_str: str) -> str | None:
        if not path_str:
            return None
        try:
            p = Path(path_str).resolve(strict=True)
        except OSError:
            return None
        if not p.is_file():
            return None
        deck_home, _, _ = _deck_user_info()
        allowed_roots = [
            Path(deck_home) / ".config" / "SaveSync" / "covers",
            Path(deck_home) / ".local" / "share" / "Steam",
            Path(deck_home) / ".steam",
        ]
        if not any(p.is_relative_to(root) for root in allowed_roots if root.exists()):
            return None
        try:
            size = p.stat().st_size
            if size <= 0 or size > 2 * 1024 * 1024:
                return None
            raw = p.read_bytes()
        except OSError:
            return None
        suffix = p.suffix.lower()
        mime = (
            "image/png"
            if suffix == ".png"
            else "image/webp"
            if suffix == ".webp"
            else "image/jpeg"
        )
        return f"data:{mime};base64,{base64.b64encode(raw).decode('ascii')}"

    def _encode_cover_map(self, mapping: dict[str, str]) -> dict[str, str]:
        out: dict[str, str] = {}
        for gid, pstr in mapping.items():
            encoded = self._cover_to_data_url(pstr)
            if encoded:
                out[str(gid)] = encoded
        return out

    async def load_local_covers(self, items: list[dict[str, str]]) -> dict[str, str]:
        def _work() -> dict[str, str]:
            out: dict[str, str] = {}
            for it in items:
                if not isinstance(it, dict):
                    continue
                gid = str(it.get("game_id") or "").strip()
                cpath = str(it.get("cover_path") or "").strip()
                if gid and cpath:
                    encoded = self._cover_to_data_url(cpath)
                    if encoded:
                        out[gid] = encoded
            return out

        return await asyncio.to_thread(_work)

    async def fetch_covers(self, force: bool = False) -> dict[str, str]:
        args = ["fetch-covers"]
        if force:
            args.append("--force")

        def _work() -> dict[str, str]:
            res = self._run_core(*args, timeout=90)
            if not isinstance(res, dict):
                return {}
            return self._encode_cover_map({str(k): str(v) for k, v in res.items()})

        return await asyncio.to_thread(_work)

    async def remove_custom_game(self, game_id: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "remove-custom",
            "--game",
            str(game_id),
            timeout=20,
            lock_kind="cfg",
        )

    async def get_game_roots(self) -> list[str]:
        return await asyncio.to_thread(self._run_core, "list-roots", timeout=20)

    async def add_game_root(self, folder_path: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "add-root",
            "--path",
            str(folder_path),
            timeout=20,
            lock_kind="cfg",
        )

    async def remove_game_root(self, folder_path: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "remove-root",
            "--path",
            str(folder_path),
            timeout=20,
            lock_kind="cfg",
        )

    async def toggle_favorite(self, game_id: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "toggle-favorite",
            "--game",
            str(game_id),
            timeout=20,
            lock_kind="cfg",
        )

    async def set_hidden(self, game_id: str, hidden: bool) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "set-hidden",
            "--game",
            str(game_id),
            "--hidden",
            "true" if hidden else "false",
            timeout=20,
            lock_kind="cfg",
        )

    async def rename_game(self, game_id: str, new_name: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "rename-game",
            "--game",
            str(game_id),
            "--name",
            str(new_name),
            timeout=20,
            lock_kind="cfg",
        )

    async def set_backups_dir(self, folder_path: str) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "set-backups-dir",
            "--path",
            str(folder_path),
            chown_path=str(folder_path),
            timeout=20,
            lock_kind="cfg",
        )

    async def clear_backups_dir(self) -> dict[str, Any]:
        return await asyncio.to_thread(
            self._run_core,
            "clear-backups-dir",
            timeout=20,
            lock_kind="cfg",
        )

    async def refresh_cover(self, game_id: str) -> dict[str, Any]:
        def _work() -> dict[str, Any]:
            res = self._run_core("refresh-cover", "--game", str(game_id), timeout=30)
            deck_home, uid, gid = _deck_user_info()
            _chown_tree(Path(deck_home) / ".config" / "SaveSync" / "covers", uid, gid)
            cp = str(res.get("cover_path") or "") if isinstance(res, dict) else ""
            encoded = self._cover_to_data_url(cp) if cp else None
            return {"ok": True, "cover_data_url": encoded}

        return await asyncio.to_thread(_work)

    async def backup_config_cloud(self) -> dict[str, Any]:
        return await asyncio.to_thread(self._run_core, "config-backup", timeout=45, lock_kind="sync")

    async def list_cloud_configs(self) -> dict[str, Any]:
        return await asyncio.to_thread(self._run_core, "config-list", timeout=45)

    async def restore_config_cloud(self, profile_id: str = "", shared_only: bool = False) -> dict[str, Any]:
        args = ["config-restore"]
        if profile_id and profile_id.strip():
            args.extend(["--profile", str(profile_id).strip()])
        if shared_only:
            args.append("--shared-only")
        return await asyncio.to_thread(self._run_core, *args, timeout=45, lock_kind="cfg")
