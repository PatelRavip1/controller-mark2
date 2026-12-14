import math
import os
import struct
import zlib


def make_png(size: int) -> bytes:
    """Render a sleek macOS Sequoia-style dark metallic controller icon PNG."""
    w = h = size
    cx = w / 2.0
    cy = h / 2.0
    rows = []
    for y in range(h):
        row = bytearray([0])
        for x in range(w):
            # Rounded squircle mask
            nx = abs(x + 0.5 - cx) / (w * 0.46)
            ny = abs(y + 0.5 - cy) / (h * 0.46)
            d = (nx**4.5 + ny**4.5) ** (1.0 / 4.5)
            if d > 1.03:
                row.extend((0, 0, 0, 0))
                continue
            alpha = 255
            if d > 0.96:
                alpha = int(255 * max(0.0, (1.03 - d) / 0.07))

            # Dark obsidian gradient background with subtle top rim highlight
            ty = y / h
            r = int(26 + 18 * (1.0 - ty))
            g = int(28 + 20 * (1.0 - ty))
            b = int(34 + 24 * (1.0 - ty))

            # Inner rim border
            if 0.89 < d <= 0.97:
                r, g, b = min(255, r + 26), min(255, g + 28), min(255, b + 36)

            # Gamepad silhouette + glowing blue ring accent
            gx = (x + 0.5 - cx) / (w * 0.30)
            gy = (y + 0.5 - cy) / (h * 0.22)
            # Center glowing blue ring
            ring = math.hypot(gx, gy)
            if 0.52 <= ring <= 0.68:
                r, g, b = 10, 132, 255  # macOS blue #0A84FF
            elif ring < 0.25:
                r, g, b = 48, 209, 88  # macOS green center dot #30D158

            # Left and right stick / dpad / action nodes
            ld = math.hypot(gx + 0.92, gy + 0.08)
            rd = math.hypot(gx - 0.92, gy + 0.08)
            if ld < 0.28 or rd < 0.28:
                r, g, b = 228, 232, 240

            row.extend((r, g, b, alpha))
        rows.append(bytes(row))

    raw = b"".join(rows)

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    idat = chunk(b"IDAT", zlib.compress(raw, 9))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + idat + chunk(b"IEND", b"")


def write_ico(path: str, png_frames: list[tuple[int, bytes]]) -> None:
    header = struct.pack("<HHH", 0, 1, len(png_frames))
    entries = []
    offset = 6 + 16 * len(png_frames)
    body = bytearray()
    for size, png in png_frames:
        dim = 0 if size >= 256 else size
        entries.append(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(png), offset))
        body.extend(png)
        offset += len(png)
    with open(path, "wb") as f:
        f.write(header)
        for e in entries:
            f.write(e)
        f.write(body)


def main() -> None:
    out_dir = os.path.join(os.path.dirname(os.path.dirname(__file__)), "src-tauri", "icons")
    os.makedirs(out_dir, exist_ok=True)
    sizes = {
        "32x32.png": 32,
        "128x128.png": 128,
        "128x128@2x.png": 256,
        "icon.png": 128,
    }
    frames = {}
    for name, sz in sizes.items():
        data = make_png(sz)
        frames[sz] = data
        with open(os.path.join(out_dir, name), "wb") as f:
            f.write(data)
    ico_frames = [(32, frames[32]), (128, frames[128]), (256, frames[256])]
    write_ico(os.path.join(out_dir, "icon.ico"), ico_frames)
    print("Generated icons in", out_dir)


if __name__ == "__main__":
    main()
