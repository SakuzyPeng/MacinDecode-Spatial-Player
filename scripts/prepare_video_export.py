"""Fetch a versioned export SDK on demand and print its local directory."""
import argparse
import hashlib
import os
from pathlib import Path
import platform
import subprocess
import tarfile
import tempfile


RELEASE = "video-export-sdk-ffmpeg-9.1-r2"
BASE = f"https://github.com/SakuzyPeng/MacinDecode-Spatial-Player/releases/download/{RELEASE}"
CACHE = Path(__file__).resolve().parents[1] / ".ci-inputs" / "video-export" / RELEASE
DIGESTS = {
    "aarch64-apple-darwin": "652f66570709ebdb037b58c5d067d21c79e93effa30c9020d7a31367401652c1",
    "x86_64-pc-windows-msvc": "0923f1a260be45e2eb6719eeca7891d6ec148d2708a358a82fe293b7107a3189",
}


def prepare(target):
    destination = CACHE / target
    marker = destination / ".archive-sha256"
    digest = DIGESTS[target]
    if marker.is_file() and marker.read_text().strip() == digest:
        return destination
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE) as work:
        archive = Path(work) / "sdk.tar.gz"
        subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location",
                        "--retry", "3", "--output", str(archive),
                        f"{BASE}/video-export-{target}.tar.gz"], check=True)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != digest:
            raise RuntimeError(f"SHA-256 mismatch for {target}")
        unpacked = Path(work) / "sdk"
        with tarfile.open(archive, "r:gz") as package:
            package.extractall(unpacked, filter="data")
        (unpacked / marker.name).write_text(digest + "\n")
        try:
            os.rename(unpacked, destination)
        except OSError:
            # A concurrent fetch may already have published the complete SDK.
            if not marker.is_file() or marker.read_text().strip() != digest:
                raise
    return destination


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=DIGESTS)
    args = parser.parse_args()
    target = args.target
    if not target:
        target = {("Darwin", "arm64"): "aarch64-apple-darwin",
                  ("Windows", "amd64"): "x86_64-pc-windows-msvc"}.get(
                      (platform.system(), platform.machine().lower()))
    if not target:
        parser.error("choose a supported build with --target")
    print(prepare(target))
