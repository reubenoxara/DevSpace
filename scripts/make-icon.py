# Draws DevSpace's app icon from the sidebar logo (src/app/Sidebar.tsx): a
# 24-unit rounded square (rx 6) in --fg (#ededed) with a black `>_` prompt
# (stroke 1.75, round caps and joins), scaled onto macOS's 824px icon body at
# 1024x1024. Anti-aliased by 4x supersampling. Standard library only.
#
# To regenerate the app's icons after changing the logo:
#   python3 scripts/make-icon.py /tmp/devspace-icon.png
#   pnpm tauri icon /tmp/devspace-icon.png --output /tmp/devspace-icons
#   cp /tmp/devspace-icons/{32x32.png,128x128.png,128x128@2x.png,icon.icns,icon.png} src-tauri/icons/
import struct, sys, zlib

N, SS = 1024, 4
BODY0, SIZE = 100.0, 824.0
S = SIZE / 24.0                      # logo units to pixels
RX = 6 * S
FG = (0xED, 0xED, 0xED)
HALF = 1.75 * S / 2

def to_px(x, y):
    return (BODY0 + x * S, BODY0 + y * S)

# M7 8.5 10.5 12 7 15.5  M12.5 15.5H17
SEGMENTS = [
    (to_px(7, 8.5), to_px(10.5, 12)),
    (to_px(10.5, 12), to_px(7, 15.5)),
    (to_px(12.5, 15.5), to_px(17, 15.5)),
]

def in_body(x, y):
    b1 = BODY0 + SIZE
    if not (BODY0 <= x <= b1 and BODY0 <= y <= b1):
        return False
    cx = min(max(x, BODY0 + RX), b1 - RX)
    cy = min(max(y, BODY0 + RX), b1 - RX)
    return (x - cx) ** 2 + (y - cy) ** 2 <= RX * RX

def dist2_to_segment(px, py, a, b):
    (ax, ay), (bx, by) = a, b
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    qx, qy = ax + t * dx, ay + t * dy
    return (px - qx) ** 2 + (py - qy) ** 2

def in_stroke(x, y):
    return any(dist2_to_segment(x, y, a, b) <= HALF * HALF for a, b in SEGMENTS)

offs = [(i + 0.5) / SS for i in range(SS)]
rows = []
for py in range(N):
    row = bytearray([0])
    for px in range(N):
        body = stroke = 0
        for oy in offs:
            for ox in offs:
                x, y = px + ox, py + oy
                if in_body(x, y):
                    body += 1
                    if in_stroke(x, y):
                        stroke += 1
        if body == 0:
            row += b"\x00\x00\x00\x00"
            continue
        light = 1 - stroke / body   # share of the light background showing
        row += bytes([round(c * light) for c in FG] + [round(255 * body / (SS * SS))])
    rows.append(bytes(row))

def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
