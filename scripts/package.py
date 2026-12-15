"""Build allowlisted portable archives with verified rclone binaries."""
import argparse
import hashlib
import io
from pathlib import Path
import re
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist-release"
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
RCLONE = "v1.76.1"
HASHES = {
    "linux": "76e009a1d5d9325eeec3f9e0f6140c48f7b06a8cc66cec4d8ce8f1024ffa6c31",
    "windows": "dd427474e0cdb8bf1461c742340c893f153ec7bede92e5c1c80659248ec1dfa8",
}


def helper(platform):
    name = f"rclone-{RCLONE}-{platform}-amd64"
    cache = ROOT / "build" / "rclone" / f"{name}.zip"
    if cache.exists():
        data = cache.read_bytes()
    else:
        url = f"https://github.com/rclone/rclone/releases/download/{RCLONE}/{cache.name}"
        request = urllib.request.Request(url, headers={"User-Agent": "SaveSync-Packager/" + VERSION})
        with urllib.request.urlopen(request, timeout=120) as resp:
            data = resp.read(128 * 1024 * 1024)
    if hashlib.sha256(data).hexdigest() != HASHES[platform]:
        raise SystemExit(f"Invalid SHA-256 for {cache.name}")
    if not cache.exists():
        cache.parent.mkdir(parents=True, exist_ok=True)
        cache.write_bytes(data)
    binary = "rclone.exe" if platform == "windows" else "rclone"
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        return z.read(f"{name}/{binary}")


def package(platform, binary):
    deck = platform == "linux"
    label = "Decky" if deck else "Windows-x64"
    exe = "bin/savesync-core" if deck else "savesync.exe"
    rc = "bin/rclone" if deck else "rclone.exe"
    files = {p: (ROOT / p).read_bytes() for p in (
        "README.md", "README.es.md", "LICENSE", "data/save_manifest.json.gz"
    )}
    if deck:
        for p in ("plugin.json", "package.json", "main.py", "dist/index.js"):
            files[p] = (ROOT / "decky-plugin" / p).read_bytes()
    files[exe] = binary.read_bytes()
    files[rc] = helper(platform)
    for p in (exe, rc):
        if not files[p].startswith(b"\x7fELF" if deck else b"MZ"):
            raise SystemExit(f"Unexpected binary format for {p}")
    DIST.mkdir(exist_ok=True)
    output = DIST / f"SaveSync-{label}-v{VERSION}.zip"
    with zipfile.ZipFile(output, "w") as z:
        for path, data in files.items():
            entry = zipfile.ZipInfo("SaveSync/" + path)
            entry.create_system = 3
            entry.external_attr = (0o100755 if path in (exe, rc) else 0o100644) << 16
            z.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED)
    with zipfile.ZipFile(output) as z:
        if z.testzip() is not None:
            raise SystemExit(f"Archive verification failed: {output}")
    print(hashlib.sha256(output.read_bytes()).hexdigest(), output.name, sep="  ")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--linux", type=Path)
    parser.add_argument("--windows", type=Path)
    args = parser.parse_args()
    if not (args.linux or args.windows):
        parser.error("Select --linux and/or --windows with the compiled binary path")
    for platform, path in vars(args).items():
        if path:
            package(platform, path)
