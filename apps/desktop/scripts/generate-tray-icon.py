#!/usr/bin/env python3
"""Monochrome tray icon for macOS menu bar (template-safe)."""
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


def render(size: int) -> bytes:
    pixels = bytearray(size * size * 4)
    cx = cy = size / 2.0
    scale = size * 0.36
    for y in range(size):
        for x in range(size):
            idx = (y * size + x) * 4
            fx, fy = x + 0.5, y + 0.5
            if not inside_shield(fx, fy, cx, cy - size * 0.02, scale):
                pixels[idx : idx + 4] = bytes([0, 0, 0, 0])
                continue
            nx = (fx - cx) / scale
            ny = (fy - (cy - size * 0.02)) / scale
            check = (
                -0.28 <= nx <= 0.08
                and -0.05 <= ny <= 0.02
                and ny >= nx * 0.85 - 0.02
            ) or (
                -0.05 <= nx <= 0.42
                and -0.02 <= ny <= 0.12
                and ny <= -nx * 0.95 + 0.08
            )
            alpha = 220 if check else 255
            pixels[idx : idx + 4] = bytes([0, 0, 0, alpha])
    return bytes(pixels)


def main() -> None:
    icons_dir = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
    icons_dir.mkdir(parents=True, exist_ok=True)
    for name, size in (("tray-icon.png", 44), ("tray-icon@2x.png", 88)):
        out = icons_dir / name
        pixels = render(size)
        write_png(out, size, size, pixels)
        if size == 88:
            (icons_dir / "tray-icon.rgba").write_bytes(pixels)
    print(f"Wrote {icons_dir / 'tray-icon@2x.png'}")


if __name__ == "__main__":
    main()
