#!/usr/bin/env python3
"""Sync crates/voocat/voocat.ico from docs/assets/logo.png.

Extracts the left cat-face (`voo` + whiskers) mark from `docs/assets/logo.png`
and composites it centered onto the warm-ivory squircle app-icon tile, then
writes a 7-size PNG-in-ICO (16/24/32/48/64/128/256) to `crates/voocat/voocat.ico`.
"""

from __future__ import annotations

import io
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
LOGO_PATH = ROOT / "docs" / "assets" / "logo.png"
ICO_PATH = ROOT / "crates" / "voocat" / "voocat.ico"
SIZES = (16, 24, 32, 48, 64, 128, 256)
TILE_BG = (252, 250, 246, 255)
MARK_BOX = (32, 91, 224, 162)  # (x0, y0, x1, y1) inside 256x256 tile


def find_x_spans(im: Image.Image) -> list[tuple[int, int]]:
    alpha = im.getchannel("A")
    w, h = im.size
    px = alpha.load()
    spans: list[tuple[int, int]] = []
    start: int | None = None
    for x in range(w):
        has_fg = any(px[x, y] > 20 for y in range(h))
        if has_fg and start is None:
            start = x
        elif not has_fg and start is not None:
            spans.append((start, x - 1))
            start = None
    if start is not None:
        spans.append((start, w - 1))
    return spans


def crop_mark(logo: Image.Image) -> Image.Image:
    spans = find_x_spans(logo)
    # Standard `voocat` wordmark has 5 horizontal spans:
    # [left whiskers + voo], [right whiskers], [c], [a], [t].
    if len(spans) >= 5:
        x0, x1 = spans[0][0], spans[1][1] + 1
        sub = logo.crop((x0, 0, x1, logo.height))
    else:
        sub = logo
    bbox = sub.getbbox()
    return sub.crop(bbox) if bbox else sub


def base_tile() -> Image.Image:
    if ICO_PATH.exists():
        try:
            old = Image.open(ICO_PATH).convert("RGBA")
            if old.size == (256, 256):
                # Preserve exact existing squircle border & shadow, clear inner artwork.
                bg = old.getpixel((128, 50))[:3] + (255,)
                draw = ImageDraw.Draw(old)
                draw.rectangle((25, 55, 230, 204), fill=bg)
                return old
        except Exception:
            pass
    # Fallback clean warm-ivory squircle tile.
    tile = Image.new("RGBA", (256, 256), (0, 0, 0, 0))
    draw = ImageDraw.Draw(tile)
    draw.rounded_rectangle(
        (14, 14, 241, 241),
        radius=56,
        fill=TILE_BG,
        outline=(220, 215, 206, 255),
        width=3,
    )
    return tile


def build_ico(tile: Image.Image) -> bytes:
    blobs: list[tuple[int, bytes]] = []
    for size in SIZES:
        frame = tile if size == 256 else tile.resize((size, size), Image.Resampling.LANCZOS)
        buf = io.BytesIO()
        frame.save(buf, format="PNG", optimize=True)
        blobs.append((size, buf.getvalue()))
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = 6 + 16 * len(blobs)
    entries = bytearray()
    payload = bytearray()
    for size, blob in blobs:
        dim = 0 if size == 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset)
        payload += blob
        offset += len(blob)
    return bytes(header + entries + payload)


def main() -> int:
    if not LOGO_PATH.exists():
        print(f"sync-icon: missing {LOGO_PATH}", file=sys.stderr)
        return 1
    logo = Image.open(LOGO_PATH).convert("RGBA")
    mark = crop_mark(logo)
    max_w = MARK_BOX[2] - MARK_BOX[0]
    max_h = 110
    scale = min(max_w / mark.width, max_h / mark.height)
    tw = max(1, int(round(mark.width * scale)))
    th = max(1, int(round(mark.height * scale)))
    resized = mark.resize((tw, th), Image.Resampling.LANCZOS)

    tile = base_tile()
    cx = (MARK_BOX[0] + MARK_BOX[2]) // 2
    cy = (MARK_BOX[1] + MARK_BOX[3]) // 2
    tile.alpha_composite(resized, (cx - tw // 2, cy - th // 2))

    data = build_ico(tile)
    ICO_PATH.write_bytes(data)
    print(f"sync-icon: wrote {ICO_PATH.relative_to(ROOT)} ({len(data)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
