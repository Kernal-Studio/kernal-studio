#!/usr/bin/env python3
"""Regenerates the PNG, Windows and macOS icons from assets/icons/kernal-studio.svg.

Needs Inkscape. To be run by hand when the SVG changes; the results are in the
repository. The last two formats are containers of PNG images.
"""

import struct
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SVG = ROOT / "assets/icons/kernal-studio.svg"
PNG_SIZE = 128  # .DirIcon of the AppImage
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
# Type of each image of an .icns file, and its size in pixels.
ICNS_TYPES = [
    (b"icp4", 16),
    (b"icp5", 32),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
]


def render(size: int, folder: str) -> bytes:
    out = Path(folder) / f"{size}.png"
    subprocess.run(
        ["inkscape", SVG, "-w", str(size), "-h", str(size), "-o", out],
        check=True,
        capture_output=True,
    )
    return out.read_bytes()


def ico(images: dict[int, bytes]) -> bytes:
    header = struct.pack("<HHH", 0, 1, len(ICO_SIZES))
    offset = len(header) + 16 * len(ICO_SIZES)
    entries, data = b"", b""
    for size in ICO_SIZES:
        png = images[size]
        side = size % 256  # 256 is written 0
        entries += struct.pack(
            "<BBBBHHII", side, side, 0, 0, 1, 32, len(png), offset + len(data)
        )
        data += png
    return header + entries + data


def icns(images: dict[int, bytes]) -> bytes:
    data = b"".join(
        kind + struct.pack(">I", len(images[size]) + 8) + images[size]
        for kind, size in ICNS_TYPES
    )
    return b"icns" + struct.pack(">I", len(data) + 8) + data


def main() -> None:
    sizes = sorted({PNG_SIZE, *ICO_SIZES, *(size for _, size in ICNS_TYPES)})
    with tempfile.TemporaryDirectory() as folder:
        images = {size: render(size, folder) for size in sizes}
    for path, data in [
        ("assets/icons/kernal-studio.png", images[PNG_SIZE]),
        ("packaging/windows/kernal-studio.ico", ico(images)),
        ("packaging/macos/kernal-studio.icns", icns(images)),
    ]:
        (ROOT / path).write_bytes(data)
        print(f"{path}: {len(data)} bytes")


if __name__ == "__main__":
    main()
