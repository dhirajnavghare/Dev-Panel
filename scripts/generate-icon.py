#!/usr/bin/env python3
"""Generates a crisp 1024x1024 PNG icon for DevPanel using only Python stdlib."""
import math
import struct
import sys
import zlib
from pathlib import Path

SIZE = 1024


def rounded_rect_sdf(x: float, y: float, left: float, top: float, w: float, h: float, r: float) -> float:
    cx = left + w * 0.5
    cy = top + h * 0.5
    qx = abs(x - cx) - (w * 0.5 - r)
    qy = abs(y - cy) - (h * 0.5 - r)
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - r


def clamp01(v: float) -> float:
    return 0.0 if v < 0.0 else (1.0 if v > 1.0 else v)


def smooth_alpha(sdf: float) -> float:
    return clamp01(0.5 - sdf)


def write_png(path: Path, width: int, height: int, rgba_bytes: bytes) -> None:
    def chunk(ctype: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)

    raw_rows = bytearray()
    stride = width * 4
    for y in range(height):
        raw_rows.append(0)
        raw_rows.extend(rgba_bytes[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw_rows), level=6)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
    path.write_bytes(png)


def render_icon(out_path: Path) -> None:
    buf = bytearray(SIZE * SIZE * 4)
    for y in range(SIZE):
        fy = y + 0.5
        t_y = fy / SIZE
        for x in range(SIZE):
            fx = x + 0.5
            t_x = fx / SIZE

            # Outer macOS squircle
            outer_sdf = rounded_rect_sdf(fx, fy, 76.0, 76.0, 872.0, 872.0, 196.0)
            a_bg = smooth_alpha(outer_sdf)
            if a_bg <= 0.0:
                continue

            # Rich slate-sapphire gradient
            r = 22.0 + 30.0 * (1.0 - t_y) + 14.0 * t_x
            g = 34.0 + 58.0 * (1.0 - t_y) + 22.0 * (1.0 - t_x)
            b = 64.0 + 104.0 * (1.0 - t_y) + 28.0 * t_x

            # Subtle inner highlight bezel
            bezel_sdf = abs(outer_sdf + 4.0) - 3.0
            a_bezel = smooth_alpha(bezel_sdf) * 0.16
            r = r * (1.0 - a_bezel) + 255.0 * a_bezel
            g = g * (1.0 - a_bezel) + 255.0 * a_bezel
            b = b * (1.0 - a_bezel) + 255.0 * a_bezel

            # Inner dashboard frame (sidebar + topbar + service rows)
            sidebar = smooth_alpha(rounded_rect_sdf(fx, fy, 224.0, 240.0, 148.0, 544.0, 36.0))
            topbar = smooth_alpha(rounded_rect_sdf(fx, fy, 408.0, 240.0, 392.0, 112.0, 32.0))
            row1_bar = smooth_alpha(rounded_rect_sdf(fx, fy, 526.0, 424.0, 274.0, 78.0, 26.0))
            row2_bar = smooth_alpha(rounded_rect_sdf(fx, fy, 526.0, 560.0, 220.0, 78.0, 26.0))
            row3_bar = smooth_alpha(rounded_rect_sdf(fx, fy, 526.0, 696.0, 168.0, 78.0, 26.0))
            glyph_a = max(sidebar, topbar, row1_bar, row2_bar, row3_bar) * 0.94

            r = r * (1.0 - glyph_a) + 236.0 * glyph_a
            g = g * (1.0 - glyph_a) + 244.0 * glyph_a
            b = b * (1.0 - glyph_a) + 255.0 * glyph_a

            # Active status dots (emerald, blue, amber)
            d1 = smooth_alpha(math.hypot(fx - 450.0, fy - 463.0) - 36.0)
            d2 = smooth_alpha(math.hypot(fx - 450.0, fy - 599.0) - 36.0)
            d3 = smooth_alpha(math.hypot(fx - 450.0, fy - 735.0) - 36.0)
            if d1 > 0.0:
                r = r * (1.0 - d1) + 52.0 * d1
                g = g * (1.0 - d1) + 211.0 * d1
                b = b * (1.0 - d1) + 153.0 * d1
            if d2 > 0.0:
                r = r * (1.0 - d2) + 77.0 * d2
                g = g * (1.0 - d2) + 156.0 * d2
                b = b * (1.0 - d2) + 255.0 * d2
            if d3 > 0.0:
                r = r * (1.0 - d3) + 251.0 * d3
                g = g * (1.0 - d3) + 191.0 * d3
                b = b * (1.0 - d3) + 36.0 * d3

            idx = (y * SIZE + x) * 4
            buf[idx] = int(min(255, max(0, r)))
            buf[idx + 1] = int(min(255, max(0, g)))
            buf[idx + 2] = int(min(255, max(0, b)))
            buf[idx + 3] = int(min(255, max(0, a_bg * 255.0)))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    write_png(out_path, SIZE, SIZE, bytes(buf))


if __name__ == "__main__":
    dest = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("assets/DevPanel-1024.png")
    render_icon(dest)
    print(f"Generated {dest}")
