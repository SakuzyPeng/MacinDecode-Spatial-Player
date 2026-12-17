"""Build the original-audio muxer from pinned source, once per recipe and target."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

VERSION = "26.02.0"
SOURCE = f"https://codeload.github.com/gpac/gpac/tar.gz/refs/tags/v{VERSION}"
SHA256 = "7a265e1cd58b317d8c9175816a54e0ab14199c21d81eb779047d7088fca52ae4"
ROOT = Path(__file__).resolve().parents[1]
RECIPE = ROOT / "scripts/native/video-export/gpac"
CACHE = ROOT / ".ci-inputs/video-export"
ARCHIVE = CACHE / f"gpac-v{VERSION}.tar.gz"


def source_archive():
    CACHE.mkdir(parents=True, exist_ok=True)
    if not ARCHIVE.is_file() or hashlib.sha256(ARCHIVE.read_bytes()).hexdigest() != SHA256:
        with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
            download = Path(tmp) / ARCHIVE.name
            subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location", "--retry", "3",
                            "--output", str(download), SOURCE], check=True)
            if hashlib.sha256(download.read_bytes()).hexdigest() != SHA256:
                raise RuntimeError("GPAC source SHA-256 mismatch")
            os.replace(download, ARCHIVE)
    return ARCHIVE


def prepare(target):
    windows = target == "x86_64-pc-windows-msvc"
    files = ["libgpac.dll", "remux.dll"] if windows else ["libgpac.dylib", "remux.dylib"]
    digest = hashlib.sha256(Path(__file__).read_bytes())
    for name in ("CMakeLists.txt", "remux.c"):
        digest.update((RECIPE / name).read_bytes())
    dest = CACHE / f"gpac-{VERSION}" / target / digest.hexdigest()[:16]
    if all((dest / name).is_file() for name in files + ["COPYING"]):
        return dest

    archive = source_archive()
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE, prefix="build-gpac-") as tmp:
        work = Path(tmp)
        # The Windows build host also has a Python without tarfile filters.
        # Feed the checksum-pinned archive over stdin so Git's tar never
        # interprets a Windows drive letter as a remote host.
        with archive.open("rb") as data:
            subprocess.run(["tar", "-xzf", "-"], cwd=work, stdin=data, check=True)
        source = work / f"gpac-{VERSION}"
        build = work / "build"
        sdk = work / "sdk"
        args = ["cmake", "-S", RECIPE, "-B", build, f"-DGPAC_ROOT={source}",
                "-DCMAKE_BUILD_TYPE=Release", f"-DCMAKE_INSTALL_PREFIX={sdk}"]
        if windows:
            args.extend(["-A", "x64"])
        else:
            args.extend(["-DCMAKE_C_COMPILER=/usr/bin/clang", "-DCMAKE_OSX_DEPLOYMENT_TARGET=14.0",
                         "-DCMAKE_OSX_ARCHITECTURES=arm64"])
        for cmd in [args, ["cmake", "--build", build, "--config", "Release", "--parallel",
                          os.environ.get("CMAKE_BUILD_PARALLEL_LEVEL", "4")],
                    ["cmake", "--install", build, "--config", "Release"]]:
            subprocess.run(cmd, cwd=work, stdout=sys.stderr, check=True)
        shutil.copyfile(source / "COPYING", sdk / "COPYING")
        for name in files:
            if not (sdk / name).is_file():
                raise RuntimeError(f"Missing GPAC runtime {name}")
        try:
            sdk.rename(dest)
        except OSError:
            if not all((dest / name).is_file() for name in files + ["COPYING"]):
                raise
    return dest


def source_bundle(folder):
    """Distribute the exact source and build recipe alongside the installers."""
    files = [source_archive(), *[RECIPE / name for name in ("CMakeLists.txt", "remux.c", "README.md")]]
    digest = hashlib.sha256()
    for path in files:
        digest.update(path.read_bytes())
    dest = folder / f"gpac-{VERSION}-{digest.hexdigest()[:12]}-source.zip"
    with zipfile.ZipFile(dest, "w") as bundle:
        for path in files:
            # Release assembly merges the two platforms' same-named archives.
            # Fix the creator OS and permissions as well as the timestamp.
            info = zipfile.ZipInfo(path.name)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            bundle.writestr(info, path.read_bytes())
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=["aarch64-apple-darwin", "x86_64-pc-windows-msvc"])
    print(prepare(parser.parse_args().target))
