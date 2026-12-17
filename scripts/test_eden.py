"""Isolated Eden discovery and transfer test using the packaged rclone alias backend."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check(core, root):
    remote = root / "cloud"
    remote.mkdir()
    title = "010069401ADB8000"
    other = "0100000011D90000"
    gid = "eden_" + title

    def device(letter):
        home = root / letter
        profile = home / "profile"
        env = dict(os.environ, USERPROFILE=str(home), HOME=str(home), APPDATA=str(home),
                   XDG_CONFIG_HOME=str(home / ".config"), XDG_DATA_HOME=str(home / ".local/share"),
                   SAVESYNC_DATA_DIR=str(profile))
        data = (home if os.name == "nt" else home / ".local/share") / "eden"
        account = data / "nand/user/save/0000000000000000" / (letter * 32)
        (account / other).mkdir(parents=True)
        (account / other / "slot").write_bytes(b"unrelated")
        cache = data / "cache/game_list"
        cache.mkdir(parents=True)
        (cache / (title + ".pv.txt")).touch()

        def run(*args):
            return json.loads(subprocess.check_output([str(core), *args], env=env))

        assert run("status")["rclone_available"]
        conf = profile / "rclone" / ((profile / "onedrive-id").read_text().strip() + ".conf")
        conf.write_text(f"[savesync]\ntype = alias\nremote = {remote.as_posix()}\n", encoding="utf8")
        return run, account, data

    pc, a, data = device("A")
    deck, b, _ = device("B")
    (data / "log").mkdir()
    (data / "log/eden_log.txt").write_text("Booting game: " + title + " | Demo (64-bit) | 1.0\n")
    (a / title / "nested").mkdir(parents=True)
    (a / title / "nested/slot").write_bytes(b"save")
    def find(run):
        return next(g for g in run("scan") if g["game_id"] == gid)
    icon = Path(__file__).resolve().parents[1] / "assets/icon_256.png"
    chosen = pc("choose-cover", "--game", gid, "--path", str(icon))
    assert Path(chosen["cover_path"]).read_bytes() == icon.read_bytes()
    game = find(pc)
    assert game["cover_path"] == chosen["cover_path"]
    assert game["name"] == "Demo" and Path(game["save_path"]) == a / title
    pc("sync", "--game", gid, "--mode", "upload")
    dest = find(deck)
    assert Path(dest["save_path"]) == b / title
    deck("sync", "--game", gid, "--mode", "download")
    assert (b / title / "nested/slot").read_bytes() == b"save"
    assert (b / other / "slot").read_bytes() == b"unrelated"
    (b.parent / ("C" * 32) / title).mkdir(parents=True)
    assert not find(deck)["save_path"]
    deck("set-path", "--game", gid, "--path", str(b / title))
    assert Path(find(deck)["save_path"]) == b / title
    print("Eden transfer, account isolation and profile selection OK")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp))
