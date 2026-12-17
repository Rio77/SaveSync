"""Exercise the actual CLI and bundled rclone without an account or network."""
import asyncio
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def round_trip(core, root):
    data = root / "profile"
    env = dict(os.environ, SAVESYNC_DATA_DIR=str(data))

    def run(*args, payload=None):
        output = subprocess.check_output([str(core), *args], env=env, input=payload)
        return json.loads(output)

    assert run("status")["rclone_available"]
    prefs = run("auto-settings")
    assert not prefs["enabled"] and prefs["favorites"]
    prefs.update(enabled=True, favorites=False)
    run("auto-settings", "--save",payload=json.dumps(prefs).encode())
    assert run("auto-settings") == prefs
    remote = root / "remote"
    remote.mkdir()
    ident = (data / "onedrive-id").read_text()
    conf = data / "rclone" / (ident + ".conf")
    conf.write_text(f"[savesync]\ntype = alias\nremote = {remote.as_posix()}\n", encoding="utf8")
    pc, deck = root / "PC saves", root / "Deck saves"
    pc.mkdir()
    deck.mkdir()
    # Test real Decky bridge events with the bundled core and an isolated cloud.
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "decky-plugin"))
    import main as bridge

    class TestPlugin(bridge.Plugin):
        def _core_env(self):
            return env

        def _core_bin(self):
            return core

    async def test_progress():
        plugin = TestPlugin()
        events = []

        async def emit(name, event):
            assert name == "savesync_progress"
            events.append(event["stage"] if event else None)

        bridge.decky.emit = emit
        game = "custom_progress"
        (pc / "slot.sav").write_bytes(b"progress")
        out = await plugin.automatic_game(game, str(pc), "Demo", "exit", "upload")
        assert out.get("replaced"), out
        assert events == ["checking", "preparing", "upload", None], events
        events.clear()
        out = await plugin.automatic_game(game, str(pc), "Demo", "exit", "upload")
        assert out.get("error") == "Unchanged" and "upload" not in events
        events.clear()
        out = await plugin.sync_game(game, "force_download", str(deck), "Demo")
        assert out.get("replaced"), out
        assert events == ["checking", "download", "verifying", None], events
        assert await plugin.current_progress() is None
        entries = await plugin.activity()
        assert [e["result"] for e in entries] == ["downloaded", "uploaded"]
        assert not entries[0]["automatic"] and entries[1]["automatic"]
        assert str(root) not in json.dumps(entries)

    asyncio.run(test_progress())
    (pc / "slot.sav").write_bytes(b"PC")
    (deck / "slot.sav").write_bytes(b"old")
    auto = ("sync", "--game", "steam_810", "--save-path", str(pc), "--automatic", "exit")
    assert run(*auto)["direction"] == "upload"
    def blocked():
        proc = subprocess.run([str(core), *auto], env=env, capture_output=True)
        assert proc.returncode and "paused" in json.loads(proc.stderr)["error"]
    (data / "game.active").touch()
    blocked()
    (data / "game.active").unlink()
    prefs["excluded"] = ["steam_810"]
    run("auto-settings", "--save",payload=json.dumps(prefs).encode())
    blocked()
    assert run("sync", "--game", "steam_810", "--save-path", str(pc))["direction"] == "up_to_date"
    prefs["excluded"] = []
    run("auto-settings", "--save",payload=json.dumps(prefs).encode())
    (pc / "slot.sav").write_bytes(b"local change")
    assert run(*auto)["direction"] == "upload"
    for source, target, value in [(pc, deck, b"PC"), (deck, pc, b"Deck")]:
        (source / "slot.sav").write_bytes(value)
        for path, mode in [(source, "upload"), (target, "download")]:
            result = run("sync", "--game", "steam_2490990", "--save-path", str(path), "--mode", mode)
            assert result["replaced"], result
        assert result["backup_created"]
        assert (target / "slot.sav").read_bytes() == value


    # Independent histories with the same simulated OneDrive, using the bundled rclone.
    deck_data = root / "Deck profile"
    env["SAVESYNC_DATA_DIR"] = str(deck_data)
    run("status")
    ident = (deck_data / "onedrive-id").read_text()
    (deck_data / "rclone" / (ident + ".conf")).write_bytes(conf.read_bytes())

    for nested in (True, False):
        game = "steam_12345" if nested else "steam_12346"
        folders = [root / ("PC " + game), root / ("Deck " + game)]
        books = [folder / "Book" for folder in folders]
        for book, settings in zip(books, [b"Ultra", b"Low"]):
            book.mkdir(parents=True)
            (book / "graphics.ini").write_bytes(settings)

        def action(device, command="sync", *args, payload=None):
            env["SAVESYNC_DATA_DIR"] = str([data, deck_data][device])
            path = (folders if nested else books)[device]
            return run(command, "--game", game, "--save-path", str(path), *args, payload=payload)

        for slot in ("one.sav", "two.sav", "extra.sav"):
            (books[0] / slot).write_bytes(slot.encode())
        prefix = "Book/" if nested else ""
        selected = [prefix + name for name in ("one.sav", "two.sav")]
        assert action(0, "set-files", payload=json.dumps(selected).encode())["ok"]
        assert action(0, "files")["selected"] == selected
        up = action(0)
        assert up["direction"] == "upload" and up["remote"]["file_count"] == 2
        assert action(1)["direction"] == "download"
        assert sorted(f.name for f in books[1].iterdir()) == ["graphics.ini", "one.sav", "two.sav"]
        assert (books[1] / "graphics.ini").read_bytes() == b"Low"
        assert (books[1] / "two.sav").read_bytes() == b"two.sav"
        assert action(1, "files")["selected"] == selected
        (books[1] / "graphics.ini").write_bytes(b"Medium")
        assert action(1)["direction"] == "up_to_date"
        slot = books[1] / "one.sav"
        slot.write_bytes(b"Deck progress")
        os.utime(slot, (1000000000, 1000000000))
        assert action(1)["direction"] == "upload"
        assert action(0)["direction"] == "download"
        assert (books[0] / "one.sav").read_bytes() == b"Deck progress"
        assert (books[0] / "graphics.ini").read_bytes() == b"Ultra"
        assert (books[0] / "extra.sav").read_bytes() == b"extra.sav"
        (books[0] / "graphics.ini").write_bytes(b"High")
        assert action(0, "restore-backup")["replaced"]
        assert (books[0] / "graphics.ini").read_bytes() == b"High"
        assert (books[0] / "one.sav").read_bytes() == b"one.sav"
        slot.write_bytes(b"more Deck progress")
        assert action(1)["direction"] == "upload"
        result = action(0)
        assert result["direction"] == "conflict" and not result["replaced"]
        assert (books[0] / "one.sav").read_bytes() == b"one.sav"


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        round_trip(Path(sys.argv[1]).resolve(), Path(folder))
