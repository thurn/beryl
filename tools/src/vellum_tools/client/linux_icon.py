"""The Linux launcher icon: a 256x256 PNG made from the macOS app icon, so that one drawing is the
app icon on every platform. Only the standard library is used."""

from __future__ import annotations

import struct
import zlib

ICON_NAME = "icon.png"
SIZE = 256
_PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def _chunk(kind: bytes, body: bytes) -> bytes:
    return (
        struct.pack(">I", len(body))
        + kind
        + body
        + struct.pack(">I", zlib.crc32(kind + body))
    )


def largest_png(icns: bytes) -> bytes:
    """The biggest PNG-coded image in an `.icns` file (its `ic09` entry, 512x512)."""
    if icns[:4] != b"icns":
        raise ValueError("not an icns file")
    best = b""
    at = 8
    while at + 8 <= len(icns):
        length = struct.unpack(">I", icns[at + 4 : at + 8])[0]
        body = icns[at + 8 : at + length]
        if body.startswith(_PNG_MAGIC) and len(body) > len(best):
            best = body
        at += length
    if not best:
        raise ValueError("the icns file holds no PNG image")
    return best


def halve_to(png: bytes, size: int = SIZE) -> bytes:
    """`png` (8-bit RGBA, not interlaced, as the app icon is) scaled down to `size` pixels square
    by averaging each block of source pixels, as a new PNG."""
    if not png.startswith(_PNG_MAGIC):
        raise ValueError("not a PNG file")
    at = 8
    data = b""
    header = b""
    while at < len(png):
        length, kind = struct.unpack(">I4s", png[at : at + 8])
        body = png[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            header = body
        elif kind == b"IDAT":
            data += body
        at += 12 + length
    width, height, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", header)
    if (depth, color, interlace) != (8, 6, 0) or width != height or width % size:
        raise ValueError(
            "the icon is not a square 8-bit RGBA PNG that scales to the size"
        )
    stride = width * 4
    raw = zlib.decompress(data)
    rows: list[bytearray] = []
    previous = bytearray(stride)
    for y in range(height):
        base = y * (stride + 1)
        kind_byte = raw[base]
        line = bytearray(raw[base + 1 : base + 1 + stride])
        for x in range(stride):
            left = line[x - 4] if x >= 4 else 0
            up = previous[x]
            corner = previous[x - 4] if x >= 4 else 0
            if kind_byte == 1:
                line[x] = (line[x] + left) & 255
            elif kind_byte == 2:
                line[x] = (line[x] + up) & 255
            elif kind_byte == 3:
                line[x] = (line[x] + (left + up) // 2) & 255
            elif kind_byte == 4:
                p = left + up - corner
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - corner)
                pick = left if pa <= pb and pa <= pc else up if pb <= pc else corner
                line[x] = (line[x] + pick) & 255
            elif kind_byte != 0:
                raise ValueError(f"unknown PNG filter {kind_byte}")
        rows.append(line)
        previous = line
    factor = width // size
    out = bytearray()
    for oy in range(size):
        out.append(0)
        for ox in range(size):
            for channel in range(4):
                total = 0
                for dy in range(factor):
                    row = rows[oy * factor + dy]
                    for dx in range(factor):
                        total += row[(ox * factor + dx) * 4 + channel]
                out.append(total // (factor * factor))
    return (
        _PNG_MAGIC
        + _chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + _chunk(b"IDAT", zlib.compress(bytes(out), 9))
        + _chunk(b"IEND", b"")
    )


def make(icns: bytes) -> bytes:
    """The launcher icon, `SIZE` pixels square, from the contents of `icon.icns`."""
    return halve_to(largest_png(icns))
