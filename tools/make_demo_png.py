"""生成 declarative-weapon 示例用的 8 位 RGBA PNG。

用法（仓库根目录）：
  python tools/make_demo_png.py examples/declarative-weapon
生成的图写到 <示例目录>/assets/*.png，随后用 tools/modc.py build 转成 .rgba。
"""

import struct
import sys
import zlib
from pathlib import Path


def png(width: int, height: int, pixel) -> bytes:
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # filter: None
        for x in range(width):
            raw += bytes(pixel(x, y))

    def chunk(kind: bytes, body: bytes) -> bytes:
        return (
            struct.pack(">I", len(body))
            + kind
            + body
            + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def bow(x: int, y: int) -> tuple[int, int, int, int]:
    edge = min(x, y, 15 - x, 15 - y)
    if edge > 1:
        return (0, 0, 0, 0)
    if x <= 3 or y <= 3:
        return (90, 210, 255, 255)
    return (240, 250, 255, 255)


def dust(x: int, y: int) -> tuple[int, int, int, int]:
    if (x - 7) ** 2 + (y - 7) ** 2 > 36:
        return (0, 0, 0, 0)
    return (150, 220, 255, 200)


def shard(x: int, y: int) -> tuple[int, int, int, int]:
    if abs(x - y) > 2:
        return (0, 0, 0, 0)
    return (120, 200, 255, 230)


def main(root: Path) -> None:
    assets = root / "assets"
    assets.mkdir(parents=True, exist_ok=True)
    (assets / "crystal_bow.png").write_bytes(png(16, 16, bow))
    (assets / "crystal_dust.png").write_bytes(png(16, 16, dust))
    (assets / "crystal_shard.png").write_bytes(png(8, 8, shard))
    print("wrote 3 png assets to", assets)


if __name__ == "__main__":
    main(Path(sys.argv[1] if len(sys.argv) > 1 else "examples/declarative-weapon"))
