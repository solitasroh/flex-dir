"""assets/flex-dir-source.png (a rounded-square tile on white) -> assets/flex-dir.ico.

    python tools/make-ico.py [source.png|.webp]

Needs Pillow and NumPy. Given a source path, it is first saved over assets/flex-dir-source.png.

The tray, the taskbar and Explorer each pick their own frame, so four are written: 16, 32, 48
and 256. 48 and 256 are the source shrunk. 16 and 32 are drawn pixel by pixel from the
source's proportions: shrunk, the 2x2 grid inside the folder blurs into one amber patch at
the sizes the tray and the taskbar use.

16, 32 and 48 are 32-bit DIBs and 256 is PNG, in that order, so the 16 frame sits at byte
70 and is 1128 bytes long (crates/flexdir-win/tests/s06_08_tray.rs).
"""

import io
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "assets" / "flex-dir-source.png"
OUT = ROOT / "assets" / "flex-dir.ico"

# Measured on the source.
TILE = (18, 21, 24)
FOLDER = (238, 158, 51)
HIGHLIGHT = (243, 171, 70)
ACTIVE = (248, 161, 38)
CELL = (188, 118, 30)

# Pixel art: one character per pixel. `.` is the tile; the tile's own rounded corners come
# from the shrunk source's alpha. `/` is half folder, half tile: a rounded folder corner.
PALETTE = {
    ".": TILE,
    "F": FOLDER,
    "h": HIGHLIGHT,
    "A": ACTIVE,
    "c": CELL,
    "/": tuple((f + t) // 2 for f, t in zip(FOLDER, TILE)),
}

ART_16 = """
................
................
................
..hhhhh.........
..FFFFFFFFFFFF..
..F..........F..
..F.AAA..ccc.F..
..F.AAA..ccc.F..
..F..........F..
..F..........F..
..F.ccc..ccc.F..
..F.ccc..ccc.F..
..F..........F..
..FFFFFFFFFFFF..
................
................
"""

ART_32 = """
................................
................................
................................
................................
................................
................................
..../hhhhhhhh/..................
....hhhhhhhhhh/.................
....FFFFFFFFFFFF/...............
....FFFFFFFFFFFFFFFFFFFFFFF/....
....FFFFFFFFFFFFFFFFFFFFFFFF....
....FF....................FF....
....FF.AAAAAAAA..cccccccc.FF....
....FF.AAAAAAAA..cccccccc.FF....
....FF.AAAAAAAA..cccccccc.FF....
....FF.AAAAAAAA..cccccccc.FF....
....FF.AAAAAAAA..cccccccc.FF....
....FF....................FF....
....FF....................FF....
....FF.cccccccc..cccccccc.FF....
....FF.cccccccc..cccccccc.FF....
....FF.cccccccc..cccccccc.FF....
....FF.cccccccc..cccccccc.FF....
....FF.cccccccc..cccccccc.FF....
....FF....................FF....
....FFFFFFFFFFFFFFFFFFFFFFFF....
..../FFFFFFFFFFFFFFFFFFFFFF/....
................................
................................
................................
................................
................................
"""


def master(source: Image.Image) -> Image.Image:
    """The tile alone, square, with the white around it made transparent.

    Each row's first and last non-white pixel bound the tile there: it is convex, so this
    follows its rounded corners without guessing their radius. Pixels near the outside that
    are lighter than the tile are its anti-aliased edge: their alpha comes from how much
    white they hold, and their colour becomes the tile's so shrinking adds no white fringe.
    """
    a = np.asarray(source.convert("RGB")).astype(np.float64)
    lum = a.min(axis=2)
    h, w = lum.shape
    dark = lum < 200
    rgba = np.zeros((h, w, 4))
    rgba[..., :3] = TILE
    for y in range(h):
        xs = np.flatnonzero(dark[y])
        if xs.size:
            left, right = max(xs[0] - 3, 0), min(xs[-1] + 3, w - 1)
            rgba[y, left : right + 1, :3] = a[y, left : right + 1]
            rgba[y, left : right + 1, 3] = 255
    inside = rgba[..., 3] > 0
    near = np.zeros_like(inside)
    for dy in range(-6, 7):
        for dx in range(-6, 7):
            near |= ~np.roll(np.roll(inside, dy, 0), dx, 1)
    fringe = inside & near & (lum > 40)
    alpha = np.clip((255 - lum) / (255 - min(TILE)), 0, 1) * 255
    rgba[fringe, 3] = alpha[fringe]
    rgba[fringe, :3] = TILE

    image = Image.fromarray(rgba.round().astype(np.uint8), "RGBA")
    rows, cols = np.flatnonzero(dark.any(1)), np.flatnonzero(dark.any(0))
    box = (cols[0] - 1, rows[0] - 1, cols[-1] + 2, rows[-1] + 2)
    tile = image.crop(box)
    side = max(tile.size)
    square = Image.new("RGBA", (side, side), TILE + (0,))
    square.paste(tile, ((side - tile.width) // 2, (side - tile.height) // 2))
    return square


def drawn(art: str, shrunk: Image.Image) -> Image.Image:
    """The pixel art in the shrunk source's alpha: the tile's corners stay as they were."""
    lines = art.strip("\n").splitlines()
    size = shrunk.width
    assert len(lines) == size and all(len(line) == size for line in lines), size
    rgb = np.array([[PALETTE[ch] for ch in line] for line in lines], dtype=np.uint8)
    alpha = np.asarray(shrunk)[..., 3:4]
    return Image.fromarray(np.concatenate([rgb, alpha], axis=2), "RGBA")


def dib(image: Image.Image) -> bytes:
    """A 32-bit icon DIB: a header of twice the height, bottom-up BGRA, an empty AND mask."""
    w, h = image.size
    bgra = np.asarray(image)[::-1][..., [2, 1, 0, 3]].tobytes()
    mask = bytes(((w + 31) // 32 * 4) * h)
    header = struct.pack("<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, len(bgra) + len(mask), 0, 0, 0, 0)
    return header + bgra + mask


def ico(frames: list[Image.Image]) -> bytes:
    blobs = []
    for frame in frames:
        if frame.width >= 256:
            out = io.BytesIO()
            frame.save(out, "PNG")
            blobs.append(out.getvalue())
        else:
            blobs.append(dib(frame))
    offset = 6 + 16 * len(frames)
    head = struct.pack("<HHH", 0, 1, len(frames))
    entries = b""
    for frame, blob in zip(frames, blobs):
        side = frame.width % 256
        entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    return head + entries + b"".join(blobs)


def main() -> None:
    if len(sys.argv) > 1:
        Image.open(sys.argv[1]).convert("RGB").save(SOURCE)
    tile = master(Image.open(SOURCE))
    shrunk = {s: tile.resize((s, s), Image.LANCZOS) for s in (16, 32, 48, 256)}
    frames = [
        drawn(ART_16, shrunk[16]),
        drawn(ART_32, shrunk[32]),
        shrunk[48],
        shrunk[256],
    ]
    OUT.write_bytes(ico(frames))
    print(f"{OUT}: {', '.join(str(f.width) for f in frames)}")


if __name__ == "__main__":
    main()
