"""Stage the shared encoder libraries produced by this specific Cargo invocation."""
import json
from pathlib import Path
import shutil
import subprocess

NAMES = {
    "windows": {"libgpac.dll", "remux.dll", "writer.dll", "avcodec-63.dll", "avformat-63.dll", "avutil-61.dll",
                "swresample-7.dll", "swscale-10.dll", "libvpl.dll"},
    "macos": {"libgpac.dylib", "remux.dylib", "writer.dylib", "libavcodec.63.dylib", "libavformat.63.dylib",
              "libavutil.61.dylib", "libswresample.7.dylib", "libswscale.10.dylib"},
}


def build(arguments, *, cwd, env):
    build = subprocess.run([*map(str, arguments), "--message-format=json-render-diagnostics"],
                           cwd=cwd, env=env, text=True, stdout=subprocess.PIPE, check=True)
    for line in build.stdout.splitlines():
        item = json.loads(line)
        if item["reason"] == "build-script-executed" and "macindecode-video-export" in item["package_id"]:
            return Path(item["out_dir"]) / "video-export"
    raise RuntimeError("The build did not provide the video export runtime")


def stage(source, destination, platform):
    destination.mkdir(parents=True)
    for name in sorted(NAMES[platform]):
        shutil.copy2(source / name, destination / name)
