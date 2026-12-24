"""Generate genuine RGBA PNG icons and multi-frame Windows .ico for AgentSticky."""

from __future__ import annotations

import struct
import zlib
from pathlib import Path

OUT_DIR = Path(__file__).resolve().parent.parent / "apps" / "desktop" / "src-tauri" / "icons"


def png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def render_sticky_icon(size: int) -> bytes:
    """Render a crisp folded-corner amber sticky note icon with subtle pin & lines."""
    rows = bytearray()
    margin = max(1, int(size * 0.08))
    radius = max(2, int(size * 0.14))
    fold = max(4, int(size * 0.25))
    right = size - margin - 1
    bottom = size - margin - 1
    left = margin
    top = margin

    def inside_rounded_box(x: int, y: int) -> bool:
        if x < left or x > right or y < top or y > bottom:
            return False
        # Corner rounding checks
        corners = [
            (left + radius, top + radius, x < left + radius and y < top + radius),
            (right - radius, top + radius, x > right - radius and y < top + radius),
            (left + radius, bottom - radius, x < left + radius and y > bottom - radius),
        ]
        for cx, cy, active in corners:
            if active:
                dx = x - cx
                dy = y - cy
                if dx * dx + dy * dy > radius * radius:
                    return False
        return True

    for y in range(size):
        rows.append(0)  # PNG filter type 0 (None)
        for x in range(size):
            # Subtle bottom-right drop shadow
            in_shadow = (
                left + 1 <= x <= right + 1
                and top + 2 <= y <= bottom + 2
                and (x + y) <= (right + bottom - fold + 3)
            )
            if not inside_rounded_box(x, y):
                if in_shadow and y >= top + 3 and x >= left + 2:
                    rows.extend((15, 23, 42, 60))
                else:
                    rows.extend((0, 0, 0, 0))
                continue

            # Folded bottom-right triangle cut away
            dist_from_corner = (right - x) + (bottom - y)
            if dist_from_corner < fold:
                rows.extend((0, 0, 0, 0))
                continue

            # Fold flap highlight
            if x >= right - fold and y >= bottom - fold and dist_from_corner >= fold:
                rows.extend((234, 179, 8, 255))
                continue

            # Top header bar (rich amber)
            header_h = max(3, int(size * 0.24))
            if y < top + header_h:
                r, g, b = 245, 158, 11
            else:
                # Warm sticky-note body gradient
                t = (y - top) / max(1, size - 2 * margin)
                r = 254
                g = int(243 - t * 20)
                b = int(172 - t * 44)

            # Subtle border stroke
            if x == left or x == right or y == top or y == bottom:
                r, g, b = 180, 110, 14

            # Pin circle centered on top header
            pin_cx = size * 0.5
            pin_cy = top + header_h * 0.5
            pin_r = max(1.5, size * 0.065)
            dx = x - pin_cx
            dy = y - pin_cy
            if dx * dx + dy * dy <= pin_r * pin_r:
                r, g, b = 220, 38, 38
            elif dx * dx + dy * dy <= (pin_r + max(1.0, size * 0.02)) ** 2:
                r, g, b = 255, 255, 255

            # Minimal note text lines
            if size >= 24:
                line_x0 = left + int(size * 0.14)
                line_x1_full = right - int(size * 0.16)
                line_x1_short = right - int(size * 0.34)
                line_h = max(1, int(size * 0.055))
                l1 = top + int(size * 0.42)
                l2 = top + int(size * 0.56)
                l3 = top + int(size * 0.70)
                if (
                    (l1 <= y < l1 + line_h and line_x0 <= x <= line_x1_full)
                    or (l2 <= y < l2 + line_h and line_x0 <= x <= line_x1_full)
                    or (l3 <= y < l3 + line_h and line_x0 <= x <= line_x1_short)
                ):
                    r, g, b = 120, 74, 15

            rows.extend((r, g, b, 255))

    raw = zlib.compress(bytes(rows), level=9)
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", ihdr) + png_chunk(b"IDAT", raw) + png_chunk(b"IEND", b"")


def build_ico(png_frames: list[tuple[int, bytes]]) -> bytes:
    header = struct.pack("<HHH", 0, 1, len(png_frames))
    offset = 6 + 16 * len(png_frames)
    entries = bytearray()
    payload = bytearray()
    for sz, png_bytes in png_frames:
        dim = 0 if sz >= 256 else sz
        entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(png_bytes), offset))
        payload.extend(png_bytes)
        offset += len(png_bytes)
    return header + bytes(entries) + bytes(payload)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    sizes = [16, 32, 48, 128, 256]
    rendered = {s: render_sticky_icon(s) for s in sizes}

    (OUT_DIR / "32x32.png").write_bytes(rendered[32])
    (OUT_DIR / "128x128.png").write_bytes(rendered[128])
    (OUT_DIR / "128x128@2x.png").write_bytes(rendered[256])
    (OUT_DIR / "icon.png").write_bytes(rendered[256])
    (OUT_DIR / "icon.ico").write_bytes(
        build_ico([(16, rendered[16]), (32, rendered[32]), (48, rendered[48]), (256, rendered[256])])
    )
    print(f"Generated icons in {OUT_DIR}")


if __name__ == "__main__":
    main()
