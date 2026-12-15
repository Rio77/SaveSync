"""Exercise the actual CLI and bundled rclone without an account or network."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def round_trip(core, root):
    data = root / "profile"
    env = dict(os.environ, SAVESYNC_DATA_DIR=str(data))

    def run(*args):
        output = subprocess.check_output([str(core), *args], env=env)
        return json.loads(output)

    assert run("status")["rclone_available"]
    remote = root / "remote"
    remote.mkdir()
    ident = (data / "onedrive-id").read_text()
    conf = data / "rclone" / (ident + ".conf")
    conf.write_text(f"[savesync]\ntype = alias\nremote = {remote.as_posix()}\n", encoding="utf8")
    pc, deck = root / "PC saves", root / "Deck saves"
    pc.mkdir()
    deck.mkdir()
    (pc / "slot.sav").write_bytes(b"PC")
    (deck / "slot.sav").write_bytes(b"old")
    for source, target, value in [(pc, deck, b"PC"), (deck, pc, b"Deck")]:
        (source / "slot.sav").write_bytes(value)
        for path, mode in [(source, "upload"), (target, "download")]:
            result = run("sync", "--game", "steam_2490990", "--save-path", str(path), "--mode", mode)
            assert result["replaced"], result
        assert result["backup_created"]
        assert (target / "slot.sav").read_bytes() == value


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        round_trip(Path(sys.argv[1]).resolve(), Path(folder))
