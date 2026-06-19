#!/usr/bin/env python3
"""Generates a macOS-style OpenADI app icon — symbol only, transparent background."""
from __future__ import annotations

import struct
import zlib
from pathlib import Path


def _chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def write_png(path: Path, width: int, height: int, rgba_pixels: bytes) -> None:
    raw = b""
    stride = width * 4
    for y in range(height):
        raw += b"\x00" + rgba_pixels[y * stride : (y + 1) * stride]
    compressed = zlib.compress(raw, 9)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n"
    png += _chunk(b"IHDR", ihdr)
    png += _chunk(b"IDAT", compressed)
    png += _chunk(b"IEND", b"")
    path.write_bytes(png)


def inside_shield(x: float, y: float, cx: float, cy: float, scale: float) -> bool:
    nx = (x - cx) / scale
    ny = (y - cy) / scale
    if ny > 0.55:
        tip_y = 0.55 - (abs(nx) / 0.72) * 0.95
        return ny <= tip_y and abs(nx) <= 0.72 * (1.0 - max(0.0, ny + 0.2) * 0.35)
    return abs(nx) <= 0.78 and -0.82 <= ny <= 0.55


def shield_color(fy: float, cy: float, scale: float) -> tuple[int, int, int]:
    t = (fy - (cy - scale * 0.55)) / (scale * 1.25)
    t = max(0.0, min(1.0, t))
    # Apple system green gradient (#34C759 → #248A3D)
    r = int(36 + (52 - 36) * (1.0 - t))
    g = int(138 + (199 - 138) * (1.0 - t))
    b = int(61 + (89 - 61) * (1.0 - t))
    return r, g, b


def render(size: int) -> bytes:
    pixels = bytearray(size * size * 4)
    cx = cy = size / 2.0
    shield_scale = size * 0.40
    shield_cy = cy - size * 0.015

    for y in range(size):
        for x in range(size):
            idx = (y * size + x) * 4
            fx, fy = x + 0.5, y + 0.5

            if not inside_shield(fx, fy, cx, shield_cy, shield_scale):
                pixels[idx : idx + 4] = bytes([0, 0, 0, 0])
                continue

            r, g, b = shield_color(fy, shield_cy, shield_scale)
            nx = (fx - cx) / shield_scale
            ny = (fy - shield_cy) / shield_scale

            # White checkmark (SF Symbol style)
            check = (
                -0.30 <= nx <= 0.06
                and -0.06 <= ny <= 0.03
                and ny >= nx * 0.88 - 0.025
            ) or (
                -0.06 <= nx <= 0.44
                and -0.03 <= ny <= 0.14
                and ny <= -nx * 0.92 + 0.10
            )
            if check:
                r, g, b = 255, 255, 255

            pixels[idx : idx + 4] = bytes([r, g, b, 255])

    return bytes(pixels)


def main() -> None:
    out = Path(__file__).resolve().parent.parent / "src-tauri" / "icons" / "app-icon-source.png"
    out.parent.mkdir(parents=True, exist_ok=True)
    write_png(out, 1024, 1024, render(1024))
    print(f"Wrote {out}")


if __name__ == "__main__":
    main()
