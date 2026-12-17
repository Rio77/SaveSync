"""Exercise whole-card transfer and rollback without a real emulator or account."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

def test(core, root):
    cloud = root / "cloud"
    cloud.mkdir()
    name = "shared.mcd"
    gid = "emu_duckstation_file_" + hashlib.sha256(name.encode()).hexdigest()[:32]
    def device(key):
        home = root / key
        data = home / "data"
        cards = home / "Documents/DuckStation/memcards"
        cards.mkdir(parents=True)
        (cards / "other.mcd").write_bytes(b"unrelated")
        env = dict(os.environ, USERPROFILE=str(home), HOME=str(home), APPDATA=str(home), LOCALAPPDATA=str(home),
                   XDG_DATA_HOME=str(home), XDG_CONFIG_HOME=str(home), SAVESYNC_DATA_DIR=str(data))
        def run(*args):
            return json.loads(subprocess.check_output([str(core), *args],env=env))
        run("status")
        conf = data / "rclone" / ((data / "onedrive-id").read_text().strip()+".conf")
        conf.write_text(f"[savesync]\ntype = alias\nremote = {cloud.as_posix()}\n")
        return run, cards
    pc, a = device("pc")
    deck, b = device("deck")
    blob = bytearray(131072)
    blob[:2] = b"MC"
    for i in (1,2):
        blob[128*i] = 0x51
        blob[128*i+10:128*i+15] = f"GAME{i}".encode()
    (a/name).write_bytes(blob)
    (b/name).write_bytes(b"old")
    item = next(g for g in pc("scan") if g["game_id"] == gid)
    assert item["alt_name"].splitlines() == ["GAME1","GAME2"]
    assert item["local"]["file_count"] == 1
    pc("sync","--game",gid,"--mode","upload","--save-path",str(a))
    deck("sync","--game",gid,"--mode","download","--save-path",str(b))
    assert (b/name).read_bytes() == blob
    assert (b/"other.mcd").read_bytes() == b"unrelated"
    (b/"other.mcd").write_bytes(b"changed")
    deck("restore-backup","--game",gid,"--save-path",str(b))
    assert (b/name).read_bytes() == b"old"
    assert (b/"other.mcd").read_bytes() == b"changed"
    print("Card grouping, transfer, byte identity, unrelated card and rollback OK")

if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        test(Path(sys.argv[1]).resolve(), Path(tmp))
