#!/usr/bin/env python3
"""Export the default listener as a classic Minecraft skin and render a preview.

Run: python3 scripts/generate-listener-skin.py (requires Pillow 10.1 or later).
Uses the existing Python environment; no Cargo build or asset cache is needed.
"""

from math import cos, radians, sin
from pathlib import Path
import re

from PIL import Image, ImageDraw, ImageFont, PngImagePlugin


ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "assets/skins"
THEME = (ROOT / "src/theme.rs").read_text(encoding="utf-8")


def token(name):
    match = re.search(
        rf"pub const {name}: Color32 = Color32::from_rgb\((\d+), (\d+), (\d+)\)",
        THEME,
    )
    if match is None:
        raise ValueError(f"Cannot find theme token {name}")
    return tuple(map(int, match.groups()))


def blend(a, b, amount):
    return tuple(x + (y - x) * amount for x, y in zip(a, b))


def rgba(rgb):
    # Match scene3d::mesh::Rgb::to_bytes, retaining precision between blends.
    return tuple(int(channel + 0.5) for channel in rgb) + (255,)


INK, TEXT, MUTED = token("INK"), token("TEXT"), token("MUTED")
SKIN = blend(MUTED, TEXT, 0.22)
PALETTE = {
    "head": rgba(blend(SKIN, INK, 0.16)),
    "arms": rgba(SKIN),
    "cloth": rgba(blend(MUTED, INK, 0.50)),
    "eyes": rgba(blend(INK, TEXT, 0.20)),
    "facing": rgba(token("ACCENT")),
}

# Canonical classic-arm UV origins and geometry, as in scene3d::skin.
# Coordinates use Y up and -Z forward. Centres are measured from the soles.
PARTS = (
    ((0, 28, 0), (8, 8, 8), (0, 0), "head"),
    ((0, 18, 0), (8, 12, 4), (16, 16), "cloth"),
    ((6, 18, 0), (4, 12, 4), (40, 16), "arms"),
    ((-6, 18, 0), (4, 12, 4), (32, 48), "arms"),
    ((2, 6, 0), (4, 12, 4), (0, 16), "cloth"),
    ((-2, 6, 0), (4, 12, 4), (16, 48), "cloth"),
)


def faces(size, origin):
    """UV rectangle, outward normal, and texture right/down directions."""
    w, h, d = size
    x, y = origin
    return (
        ((x + d, y, w, d), (0, 1, 0), (-1, 0, 0), (0, 0, -1)),
        ((x + d + w, y, w, d), (0, -1, 0), (-1, 0, 0), (0, 0, -1)),
        ((x, y + d, d, h), (1, 0, 0), (0, 0, -1), (0, -1, 0)),
        ((x + d, y + d, w, h), (0, 0, -1), (-1, 0, 0), (0, -1, 0)),
        ((x + d + w, y + d, d, h), (-1, 0, 0), (0, 0, 1), (0, -1, 0)),
        ((x + 2 * d + w, y + d, w, h), (0, 0, 1), (1, 0, 0), (0, -1, 0)),
    )


def make_skin():
    atlas = Image.new("RGBA", (64, 64))
    draw = ImageDraw.Draw(atlas)
    for _, size, origin, tone in PARTS:
        for (x, y, w, h), *_ in faces(size, origin):
            draw.rectangle((x, y, x + w - 1, y + h - 1), fill=PALETTE[tone])

    # Smaller eyes and a vertically reduced, centred orange facing cue.
    # The even-width face needs a 2-pixel nose to preserve its centreline.
    # Face details live only on the raised hat layer. The plain base underneath
    # avoids doubled silhouettes when viewed from an angle.
    origin_x = 40
    for x, y, w, h, tone in ((2, 3, 1, 1, "eyes"),
                             (5, 3, 1, 1, "eyes"),
                             (3, 5, 2, 1, "facing")):
        draw.rectangle(
            (origin_x + x, 8 + y, origin_x + x + w - 1, 8 + y + h - 1),
            fill=PALETTE[tone],
        )

    metadata = PngImagePlugin.PngInfo()
    metadata.add_text("Title", "MacinDecode Listener")
    metadata.add_text("Model", "Steve / classic / 4-pixel arms")
    metadata.add_text("Layers", "Base + face overlay")
    metadata.add_text("Source", "src/scene3d/figure.rs; src/scene3d/scene.rs; src/theme.rs")
    path = OUTPUT / "listener.png"
    atlas.save(path, pnginfo=metadata, optimize=True)
    # Preserve the earlier download name as an identical copy.
    (OUTPUT / "listener-layered.png").write_bytes(path.read_bytes())
    return atlas


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def render(atlas, yaw, width=380, height=520):
    """Orthographic preview sampled from the actual exported atlas."""
    azimuth, elevation = radians(yaw), radians(12)
    eye = (sin(azimuth) * cos(elevation), sin(elevation), -cos(azimuth) * cos(elevation))
    right = (cos(azimuth), 0, sin(azimuth))
    up = (-sin(elevation) * sin(azimuth), cos(elevation), sin(elevation) * cos(azimuth))
    scale, supersample = 14, 3
    canvas = Image.new("RGBA", (width * supersample, height * supersample))
    draw = ImageDraw.Draw(canvas)
    tiles = []
    parts = [(centre, size, origin, 0) for centre, size, origin, _ in PARTS]
    parts.append(((0, 28, 0), (8, 8, 8), (32, 0), 1))
    for centre, size, origin, inflate in parts:
        for (tx, ty, w, h), normal, face_right, down in faces(size, origin):
            if dot(normal, eye) <= 0:
                continue

            def point(x, y):
                return tuple(
                    centre[i] + (size[i] + inflate) * (
                        normal[i] * 0.5 + face_right[i] * (x / w - 0.5)
                        + down[i] * (y / h - 0.5)
                    ) for i in range(3)
                )

            for row in range(h):
                for col in range(w):
                    colour = atlas.getpixel((tx + col, ty + row))
                    if colour[3] == 0:
                        continue
                    corners = [point(col, row), point(col + 1, row),
                               point(col + 1, row + 1), point(col, row + 1)]
                    shade = 1.0 if normal[1] > 0 else 0.82 if normal[0] else 0.92
                    fill = tuple(round(c * shade) for c in colour[:3]) + (255,)
                    projected = []
                    for p in corners:
                        local = (p[0], p[1] - 16, p[2])
                        projected.append((
                            (width / 2 + scale * dot(local, right)) * supersample,
                            (height / 2 - scale * dot(local, up)) * supersample,
                        ))
                    depth = sum(dot(p, eye) for p in corners) / 4
                    tiles.append((depth, projected, fill))
    for _, corners, fill in sorted(tiles, key=lambda tile: tile[0]):
        draw.polygon(corners, fill=fill)
    return canvas.resize((width, height), Image.Resampling.LANCZOS)


def make_preview(atlas):
    page = Image.new("RGB", (1200, 760), token("BACKGROUND"))
    draw = ImageDraw.Draw(page)
    title = ImageFont.load_default(size=42)
    label = ImageFont.load_default(size=22)
    small = ImageFont.load_default(size=18)
    draw.text((48, 34), "LISTENER", font=title, fill=INK)
    draw.text((50, 94), "MacinDecode Spatial Player / Face overlay", font=label, fill=MUTED)
    draw.line((48, 140, 1152, 140), fill=token("BORDER"), width=2)
    for x, yaw, caption in ((60, 30, "FRONT"), (450, 210, "BACK")):
        draw.ellipse((x + 90, 615, x + 290, 639), fill=token("HOVER"))
        figure = render(atlas, yaw)
        page.paste(figure, (x, 154), figure)
        draw.text((x + 155, 698), caption, font=small, fill=MUTED)

    # Enlarged UV is a preview only. The import file remains exactly 64x64.
    checker = Image.new("RGB", (256, 256), token("SURFACE"))
    checks = ImageDraw.Draw(checker)
    for y in range(0, 256, 16):
        for x in range(0, 256, 16):
            if (x // 16 + y // 16) % 2:
                checks.rectangle((x, y, x + 15, y + 15), fill=token("BORDER"))
    enlarged = atlas.resize((256, 256), Image.Resampling.NEAREST)
    checker.paste(enlarged, (0, 0), enlarged)
    page.paste(checker, (876, 228))
    for y, text in ((190, "SKIN ATLAS"), (520, "64 x 64 PNG / RGBA"),
                    (558, "Classic / Steve"), (596, "4-pixel arms")):
        draw.text((876, y), text, font=small, fill=INK)
    for index, colour in enumerate(PALETTE.values()):
        x = 876 + index * 40
        draw.rectangle((x, 650, x + 28, 678), fill=colour[:3])
    path = OUTPUT / "listener-preview.png"
    page.save(path, optimize=True)
    (OUTPUT / "listener-layered-preview.png").write_bytes(path.read_bytes())


if __name__ == "__main__":
    OUTPUT.mkdir(parents=True, exist_ok=True)
    skin = make_skin()
    make_preview(skin)
    for name in ("listener.png", "listener-preview.png",
                 "listener-layered.png", "listener-layered-preview.png"):
        path = OUTPUT / name
        print(f"{path.relative_to(ROOT)} ({path.stat().st_size:,} bytes)")
