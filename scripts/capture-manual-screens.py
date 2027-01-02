#!/usr/bin/env python3
"""Take the manual's screenshots from the real player, in both languages.

Linux only. It runs target/debug/macindecode-spatial-player on a virtual
display and drives it with the pointer and the keyboard. Needs Xvfb with
`-displayfd` support, xdotool,
ImageMagick's `import`, ffmpeg with its E-AC-3 encoder, Pillow and a Vulkan
driver; Mesa's software one (mesa-vulkan-drivers) will do:

    cargo build
    python3 scripts/capture-manual-screens.py

The albums are synthesised here: short E-AC-3 tones with made-up names and drawn
covers, so a picture never shows anybody's music. The stage plays the built-in
demo. A Linux build has no audio output, and its stage says so; the manual does
too. What only macOS and Windows have, the room renderer and Export Video, has
to be captured there.

Positions are in points of a 1440 x 900 window. When a layout moves, keep the raw
captures with --raw DIR and move MARKS and the clicks to fit.
"""

from contextlib import contextmanager
from pathlib import Path
import argparse
import io
import json
import os
import select
import sqlite3
import subprocess
import tempfile
import time

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
PLAYER = ROOT / "target/debug/macindecode-spatial-player"
OUTPUT = ROOT / "assets/manual"
SCALE, WIDTH, HEIGHT = 2, 1440, 900
# What the manual's numbered lists refer to, over the corner of each region.
INK, PAPER = "#332a1f", "#fffefa"

# Chinese and English album, artist; songs; the cover's colours and pattern. The
# wall is sorted by artist, and the first, which has the lyrics, stays first.
ALBUMS = [
    (("潮汐练习", "Tidal Studies"), ("一苇合奏", "Aster Quay Ensemble"),
     [("涨潮", "Rising Tide"), ("浅滩", "Shallows"), ("灯塔", "Lighthouse")],
     ("#20454f", "#e9dcc3", "#d98b4a"), "waves"),
    (("纸飞机", "Paper Planes"), ("沈一舟", "Lena Lindqvist"),
     [("折痕", "Creases"), ("顺风", "Tailwind")],
     ("#d9c7a3", "#a8432f", "#33302a"), "triangles"),
    (("夜航班", "Night Flight"), ("云层之上", "Upper Air"),
     [("跑道", "Runway"), ("舷窗", "Window Seat"), ("巡航", "Cruise")],
     ("#1d2233", "#8a94b8", "#f0c75e"), "moon"),
    (("格子城", "Grid City"), ("方块乐队", "The Square Band"),
     [("一号线", "Line One"), ("转角", "Corners")],
     ("#e7e1d4", "#4a6b57", "#c9683a"), "grid"),
    (("慢火", "Slow Fire"), ("柴可可", "Ember Road"),
     [("余温", "Embers"), ("炉边", "Hearth")],
     ("#5b2a22", "#e08a3c", "#f3d9a4"), "rings"),
    (("晴雨表", "Barometer"), ("木下四重奏", "Underwood Quartet"),
     [("低气压", "Low Pressure"), ("放晴", "Clearing")],
     ("#9db4b8", "#f4efe2", "#3b4d57"), "bars"),
    (("旧地图", "Old Maps"), ("罗盘", "Compass Rose"),
     [("等高线", "Contours"), ("河口", "Estuary")],
     ("#c9b48c", "#6d5636", "#a8432f"), "grid"),
    (("雪线", "Snowline"), ("阿北", "Mara Holt"),
     [("初雪", "First Snow"), ("背风坡", "Lee Side")],
     ("#dfe6e6", "#7d98a1", "#2f4858"), "triangles"),
    (("港口来信", "Harbour Letters"), ("白帆", "White Sail"),
     [("邮戳", "Postmark"), ("归航", "Homeward")],
     ("#33566b", "#c7d5cf", "#e0a458"), "moon"),
    (("花火", "Fireworks"), ("金鱼组", "Goldfish"),
     [("引线", "Fuse"), ("散场", "After the Show")],
     ("#2b1f33", "#b04a5a", "#f2c14e"), "rings"),
    (("林间", "Among the Trees"), ("苔", "Moss"),
     [("树荫", "Shade"), ("溪声", "Brook")],
     ("#dfe3cf", "#5e7a52", "#c98a3a"), "bars"),
    (("盐", "Salt"), ("晒场", "Drying Yard"),
     [("正午", "Noon"), ("结晶", "Crystals")],
     ("#efe6d8", "#b9a58a", "#3f6f78"), "waves"),
    (("街灯", "Street Lamps"), ("末班车", "Last Tram"),
     [("站台", "Platform"), ("终点", "Terminus")],
     ("#31343a", "#e3b04b", "#d9653b"), "grid"),
    (("候鸟", "Migrants"), ("南风", "South Wind"),
     [("起飞", "Take-off"), ("湿地", "Wetland")],
     ("#a9c0c4", "#f5efe0", "#b5523b"), "triangles"),
    (("窗格", "Window Panes"), ("秋分", "Equinox"),
     [("斜阳", "Low Sun"), ("影子", "Shadows")],
     ("#d98b4a", "#f6e3bf", "#5b2a22"), "rings"),
    (("石阶", "Stone Steps"), ("山行", "Hillwalkers"),
     [("苔痕", "Lichen"), ("山门", "Gate")],
     ("#6f7468", "#cfd2bf", "#e0a458"), "bars"),
    (("远洋", "Open Sea"), ("长浪", "Long Swell"),
     [("罗经", "Binnacle"), ("季风", "Monsoon")],
     ("#16323f", "#5d8b99", "#f0c75e"), "moon"),
]
LAYOUTS = {"Subtitles": ("字幕", "Subtitles"), "Screen": ("屏幕", "Screen"),
           "Wall": ("墙面", "Wall"), "Page": ("整页", "Page")}
# On the stage's timeline, where the demo's three voices circle the listener.
DEMO_ORBIT = (118, 830)
# And where its keyboard plays, which puts the notes in front of the listener.
DEMO_KEYS = (194, 830)
# The scene below its toolbar, clear of the arrow that folds the stage's column.
SCENE = (342, 58, 1440, 900)
# The manual's numbered lists, in order: each number sits on the edge of the part
# it names, or in an empty spot of it.
MARKS = {
    "library": [(84, 600), (400, 57), (171, 205), (1140, 400), (345, 807), (762, 807), (1182, 807)],
    "stage": [(165, 57), (165, 330), (330, 740), (165, 807), (480, 57), (785, 57), (920, 57),
              (400, 120), (1244, 480)],
}
# The first line lasts until every layout has been taken.
LYRICS = [
    (0, 22, "海水慢慢漫过脚踝", "The water climbs above my feet"),
    (22, 28, "我们在浅滩上数着灯火", "We count the lights along the shore"),
    (28, 34, "风把声音带到很远的地方", "The wind carries every sound away"),
    (34, 40, "等潮水再一次退去", "Until the tide goes out once more"),
]


def cover(colours, pattern, path):
    ground, main, accent = colours
    image = Image.new("RGB", (900, 900), ground)
    draw = ImageDraw.Draw(image)
    if pattern == "waves":
        draw.rectangle((560, 130, 720, 290), fill=accent)
        for row in range(5):
            y = 430 + row * 95
            draw.polygon([(x, y + (36 if (x // 90 + row) % 2 else 0)) for x in range(0, 991, 90)]
                         + [(900, y + 70), (0, y + 70)], fill=main if row % 2 == 0 else ground)
    elif pattern == "triangles":
        for i, (x, y) in enumerate([(120, 620), (330, 430), (540, 240)]):
            draw.polygon([(x, y + 120), (x + 260, y), (x + 120, y + 190)], fill=main if i < 2 else accent)
    elif pattern == "moon":
        draw.rectangle((520, 160, 720, 360), fill=accent)
        for row in range(4):
            draw.rectangle((0, 560 + row * 80, 900, 590 + row * 80), fill=main)
    elif pattern == "grid":
        for i in range(36):
            x, y = 90 + i % 6 * 125, 90 + i // 6 * 125
            draw.rectangle((x, y, x + 95, y + 95), fill=accent if i in (8, 21, 26) else main)
    elif pattern == "rings":
        for i, size in enumerate(range(380, 40, -70)):
            draw.rectangle((450 - size, 470 - size, 450 + size, 470 + size),
                           fill=main if i % 2 == 0 else ground)
        draw.rectangle((410, 430, 490, 510), fill=accent)
    else:
        for i, height in enumerate((280, 430, 360, 600, 520, 690, 450)):
            x = 90 + i * 105
            draw.rectangle((x, 800 - height, x + 70, 800), fill=accent if i == 5 else main)
    image.save(path, quality=92)


def library(folder, language):
    """Small albums the player can really open: one tone, under many names."""
    folder.mkdir(parents=True)
    tone = folder.parent / "tone.eac3"
    channels = "|".join(f"0.12*sin(2*PI*{200 * (1 + c * .25):.1f}*t)"
                        f"*(0.55+0.45*sin(2*PI*t/{4 + c}+{c}))" for c in range(6))
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                    f"aevalsrc={channels}:c=5.1:s=48000:d=40", "-c:a", "eac3",
                    "-b:a", "256k", tone], check=True)
    for number, (album, artist, songs, colours, pattern) in enumerate(ALBUMS):
        home = folder / f"{number}"
        home.mkdir()
        cover(colours, pattern, home / "cover.jpg")
        for track, title in enumerate(songs, 1):
            tags = {"title": title[language], "album": album[language],
                    "artist": artist[language], "album_artist": artist[language],
                    "date": "2026", "track": track}
            subprocess.run(["ffmpeg", "-loglevel", "error", "-i", tone, "-c", "copy",
                            *(part for name, value in tags.items()
                              for part in ("-metadata", f"{name}={value}")),
                            home / f"{track}.mp4"], check=True)
            if number == 0:
                lines = "".join(
                    f'<p begin="{a}s" end="{b}s">{zh if language == 0 else en}'
                    f'<span ttm:role="x-translation" xml:lang="{"en" if language == 0 else "zh"}">'
                    f"{en if language == 0 else zh}</span></p>" for a, b, zh, en in LYRICS)
                (home / f"{track}.ttml").write_text(
                    '<tt xmlns="http://www.w3.org/ns/ttml" '
                    'xmlns:ttm="http://www.w3.org/ns/ttml#metadata" '
                    f'xml:lang="{"zh-Hans" if language == 0 else "en"}"><body><div>{lines}'
                    "</div></body></tt>", encoding="utf-8")


def stop(process):
    process.terminate()
    try:
        process.wait(timeout=20)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


class Player:
    """One run of the player in a window that fills the display."""

    def __init__(self, display, data):
        self.environment = dict(os.environ, DISPLAY=display, LANG="C.UTF-8",
                                WINIT_X11_SCALE_FACTOR=str(SCALE), WGPU_BACKEND="vulkan")
        # winit prefers Wayland even when DISPLAY points to our Xvfb.
        for name in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET"):
            self.environment.pop(name, None)
        software = Path("/usr/share/vulkan/icd.d/lvp_icd.json")
        if software.is_file():
            self.environment.setdefault("VK_ICD_FILENAMES", str(software))
        self.process = subprocess.Popen([PLAYER, "--data-dir", data], env=self.environment,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def place_window(self):
        for _ in range(120):
            found = subprocess.run(["xdotool", "search", "--onlyvisible", "--pid",
                                    str(self.process.pid)], env=self.environment,
                                   capture_output=True, text=True).stdout.split()
            if found or self.process.poll() is not None:
                break
            time.sleep(.5)
        if not found:
            raise RuntimeError(f"The player opened no window (exit {self.process.poll()})")
        self.window = found[0]
        self.tool("windowmove", self.window, 0, 0, "windowsize", self.window, WIDTH * SCALE, HEIGHT * SCALE)
        self.tool("windowfocus", self.window)
        time.sleep(3)

    def tool(self, *arguments):
        subprocess.run(["xdotool", *map(str, arguments)], env=self.environment, check=True)

    def click(self, x, y, *, times=1, wait=1.):
        self.tool("mousemove", x * SCALE, y * SCALE)
        time.sleep(.2)
        self.tool("click", "--repeat", times, "--delay", 90, 1)
        time.sleep(wait)

    def key(self, name, *, wait=.8):
        self.tool("key", name)
        time.sleep(wait)

    def shot(self, x=640, y=3):
        """The window, with the pointer parked where it points at nothing."""
        self.tool("mousemove", x * SCALE, y * SCALE)
        time.sleep(1.2)
        png = subprocess.run(["import", "-window", self.window, "png:-"], env=self.environment,
                             capture_output=True, check=True).stdout
        return Image.open(io.BytesIO(png)).convert("RGB")


@contextmanager
def screen():
    """Let Xvfb reserve a free display and report its number when ready."""
    command = ["Xvfb", "-displayfd", "1", "-nolisten", "tcp", "-screen", "0",
               f"{WIDTH * SCALE}x{HEIGHT * SCALE}x24"]
    with subprocess.Popen(command, stdout=subprocess.PIPE) as server:
        try:
            if not select.select([server.stdout], [], [], 15)[0]:
                raise RuntimeError("Timed out waiting for Xvfb")
            # Xvfb writes one decimal number and a newline to the pipe.
            reply = server.stdout.read1(32)
            if not reply.endswith(b"\n") or not reply[:-1].isdigit() or server.poll() is not None:
                raise RuntimeError("Xvfb did not start a private display")
            yield f":{int(reply)}"
        finally:
            stop(server)


@contextmanager
def player(display, data, **preferences):
    """Run with these preferences over the saved ones; nested names use `__`."""
    settings = data / "settings.json"
    if settings.is_file():
        document = json.loads(settings.read_text(encoding="utf-8"))
        for name, value in preferences.items():
            *path, last = name.split("__")
            place = document["preferences"]
            for step in path:
                place = place[step]
            place[last] = value
        settings.write_text(json.dumps(document), encoding="utf-8")
    running = Player(display, data)
    try:
        running.place_window()
        yield running
    finally:
        stop(running.process)


def capture(language, display, work, wanted):
    """The raw pictures of one language, by name."""
    data, music = work / "data", work / "music"
    library(music, language)
    with player(display, data):
        pass
    with sqlite3.connect(data / "library.sqlite3") as database:
        database.execute("INSERT INTO library_roots(path,position) VALUES (?,0)", [bytes(music)])
    first_album, demo, queue_button, thumbnail = (339, 140), (168, 140), (626, 870), (134, 854)
    with player(display, data, language=("zh-CN", "en")[language], meter_bank=True) as app:
        # Tags and covers come first, then the content IDs: the wall is whole after both.
        time.sleep(20)
        if "pages" in wanted:
            app.click(*first_album, times=2, wait=2)
            app.click(*queue_button, wait=1)
            yield "library", app.shot()
            app.click(*queue_button)
            app.click(*demo, times=2, wait=3)
            app.click(*DEMO_ORBIT, wait=4)
            yield "stage", app.shot()
    if "listener" in wanted:
        with player(display, data, meter_bank=False, camera__listener__active=True) as app:
            app.click(*demo, times=2, wait=3)
            app.click(*DEMO_KEYS, wait=1.6)
            yield "listener", app.shot()
    for mode in LAYOUTS if "lyrics" in wanted else ():
        with player(display, data, lyrics__style__mode=mode, meter_bank=False,
                    camera__listener__active=False) as app:
            app.click(*first_album, times=2, wait=1)
            app.click(*thumbnail, wait=10)
            yield mode, app.shot()


def lettering(size):
    """The interface's own font, which the build has fetched and checked."""
    found = sorted((ROOT / "target/debug/build").glob("macindecode-spatial-player-*/out/*CJK*"))
    return ImageFont.truetype(found[-1], size)


def marked(image, places):
    """Number the parts, as square as everything else in the interface."""
    draw, font = ImageDraw.Draw(image), lettering(17 * SCALE)
    half = 13 * SCALE
    for number, (x, y) in enumerate(places, 1):
        x, y = x * SCALE, y * SCALE
        draw.rectangle((x - half - 3, y - half - 3, x + half + 3, y + half + 3), fill=PAPER)
        draw.rectangle((x - half, y - half, x + half, y + half), fill=INK)
        draw.text((x, y), str(number), font=font, fill=PAPER, anchor="mm")
    return image


def scene(image):
    return image.crop([edge * SCALE for edge in SCENE])


def layouts(pictures, language):
    """The four lyric layouts on one sheet, each under its name."""
    width, gap, band = 880, 24, 52
    height = round(width * (SCENE[3] - SCENE[1]) / (SCENE[2] - SCENE[0]))
    sheet = Image.new("RGB", (2 * width + 3 * gap, 2 * (height + band) + gap), PAPER)
    draw, font = ImageDraw.Draw(sheet), lettering(26)
    for index, (mode, names) in enumerate(LAYOUTS.items()):
        x = gap + index % 2 * (width + gap)
        y = index // 2 * (height + band)
        draw.text((x, y + band // 2 + 2), names[language], font=font, fill=INK, anchor="lm")
        sheet.paste(scene(pictures[mode]).resize((width, height), Image.LANCZOS), (x, y + band))
        draw.rectangle((x, y + band, x + width - 1, y + band + height - 1), outline="#d9ccba")
    return sheet


def save(image, name, language, width=None):
    """Few colours are enough for the interface, and keep the repository small."""
    if width:
        image = image.resize((width, round(image.height * width / image.width)), Image.LANCZOS)
    path = OUTPUT / (f"{name}.zh.png" if language == 0 else f"{name}.png")
    path.parent.mkdir(parents=True, exist_ok=True)
    image.quantize(256, Image.Quantize.MEDIANCUT, kmeans=2, dither=Image.Dither.NONE).save(path, optimize=True)
    print(f"{path}: {path.stat().st_size:,} bytes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--language", choices=("zh", "en"), action="append")
    parser.add_argument("--only", choices=("pages", "listener", "lyrics"), action="append",
                        help="take one group; repeatable")
    parser.add_argument("--raw", type=Path, help="also keep the untouched captures here")
    arguments = parser.parse_args()
    for index, name in enumerate(("zh", "en")):
        if arguments.language and name not in arguments.language:
            continue
        lyrics = {}
        with tempfile.TemporaryDirectory() as folder, screen() as shown:
            for key, picture in capture(index, shown, Path(folder),
                                        arguments.only or ("pages", "listener", "lyrics")):
                if arguments.raw:
                    arguments.raw.mkdir(parents=True, exist_ok=True)
                    picture.save(arguments.raw / f"{key}.{name}.png")
                if key in LAYOUTS:
                    lyrics[key] = picture
                elif key == "listener":
                    save(scene(picture), "listener-view", index, 1400)
                else:
                    save(marked(picture, MARKS[key]), key, index, 1800)
        if lyrics:
            save(layouts(lyrics, index), "lyric-layouts", index)
