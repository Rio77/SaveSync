#!/usr/bin/env python3
"""Generate SaveSync's full-bleed transparent cloud-sync icon (PNG + multi-res Windows ICO)."""

import math
import struct
import zlib
from pathlib import Path


def clamp(v: float, lo: float, hi: float) -> float:
    return lo if v < lo else (hi if v > hi else v)


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = clamp((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def mix(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def mix_rgb(c0: tuple[float, float, float], c1: tuple[float, float, float], t: float) -> tuple[float, float, float]:
    return (mix(c0[0], c1[0], t), mix(c0[1], c1[1], t), mix(c0[2], c1[2], t))


def sd_circle(px: float, py: float, cx: float, cy: float, r: float) -> float:
    return math.hypot(px - cx, py - cy) - r


def sd_segment(px: float, py: float, ax: float, ay: float, bx: float, by: float) -> float:
    pax, pay = px - ax, py - ay
    bax, bay = bx - ax, by - ay
    denom = bax * bax + bay * bay
    h = clamp((pax * bax + pay * bay) / denom, 0.0, 1.0) if denom > 0.0 else 0.0
    return math.hypot(pax - bax * h, pay - bay * h)


def sd_triangle(px: float, py: float, p0: tuple[float, float], p1: tuple[float, float], p2: tuple[float, float]) -> float:
    edges = ((p1[0] - p0[0], p1[1] - p0[1]), (p2[0] - p1[0], p2[1] - p1[1]), (p0[0] - p2[0], p0[1] - p2[1]))
    vecs = ((px - p0[0], py - p0[1]), (px - p1[0], py - p1[1]), (px - p2[0], py - p2[1]))
    pq = []
    for (ex, ey), (vx, vy) in zip(edges, vecs):
        denom = ex * ex + ey * ey
        t = clamp((vx * ex + vy * ey) / denom, 0.0, 1.0)
        dx, dy = vx - ex * t, vy - ey * t
        pq.append(dx * dx + dy * dy)
    s = 1.0 if (edges[0][0] * edges[2][1] - edges[0][1] * edges[2][0]) >= 0.0 else -1.0
    d0 = min(pq[0], pq[1], pq[2])
    c_min = min(
        s * (vecs[0][0] * edges[0][1] - vecs[0][1] * edges[0][0]),
        s * (vecs[1][0] * edges[1][1] - vecs[1][1] * edges[1][0]),
        s * (vecs[2][0] * edges[2][1] - vecs[2][1] * edges[2][0]),
    )
    return -math.sqrt(d0) if c_min > 0.0 else math.sqrt(d0)


def angle_diff_signed(a: float, b: float) -> float:
    return (a - b + math.pi) % (2.0 * math.pi) - math.pi


def sd_arc_round(px: float, py: float, cx: float, cy: float, r: float, a_start: float, a_end: float, half_w: float) -> float:
    dx, dy = px - cx, py - cy
    ang = math.atan2(dy, dx)
    mid = 0.5 * (a_start + a_end)
    half_span = 0.5 * (a_end - a_start)
    rel = angle_diff_signed(ang, mid)
    if abs(rel) <= half_span:
        return abs(math.hypot(dx, dy) - r) - half_w
    ax, ay = cx + r * math.cos(a_start), cy + r * math.sin(a_start)
    bx, by = cx + r * math.cos(a_end), cy + r * math.sin(a_end)
    return min(math.hypot(px - ax, py - ay), math.hypot(px - bx, py - by)) - half_w


def make_arrowhead(cx: float, cy: float, r: float, angle: float, tip_fwd: float, wing_back: float, wing_out: float):
    px = cx + r * math.cos(angle)
    py = cy + r * math.sin(angle)
    tx, ty = -math.sin(angle), math.cos(angle)
    rx, ry = math.cos(angle), math.sin(angle)
    tip = (px + tx * tip_fwd, py + ty * tip_fwd)
    w_outer = (px - tx * wing_back + rx * wing_out, py - ty * wing_back + ry * wing_out)
    w_inner = (px - tx * wing_back - rx * wing_out, py - ty * wing_back - ry * wing_out)
    return tip, w_outer, w_inner


def sd_cloud(px: float, py: float) -> float:
    d_dome = sd_circle(px, py, 0.480, 0.420, 0.275)
    d_left = sd_circle(px, py, 0.255, 0.610, 0.205)
    d_right = sd_circle(px, py, 0.730, 0.595, 0.220)
    d_base = sd_segment(px, py, 0.255, 0.630, 0.730, 0.630) - 0.185
    return min(d_dome, d_left, d_right, d_base)


def sd_sync_arrows(u: float, v: float, cx: float, cy: float) -> float:
    ring_r = 0.140
    stroke_hw = 0.032

    a1_s, a1_e = math.radians(-156.0), math.radians(-26.0)
    a2_s, a2_e = math.radians(24.0), math.radians(154.0)

    d_arc1 = sd_arc_round(u, v, cx, cy, ring_r, a1_s, a1_e, stroke_hw)
    d_arc2 = sd_arc_round(u, v, cx, cy, ring_r, a2_s, a2_e, stroke_hw)

    h1 = make_arrowhead(cx, cy, ring_r, a1_e + 0.04, 0.068, 0.026, 0.072)
    h2 = make_arrowhead(cx, cy, ring_r, a2_e + 0.04, 0.068, 0.026, 0.072)
    d_tri1 = sd_triangle(u, v, *h1)
    d_tri2 = sd_triangle(u, v, *h2)
    return min(d_arc1, d_arc2, d_tri1, d_tri2)


def sample_pixel(u: float, v: float, aa: float) -> tuple[float, float, float, float]:
    d_cl = sd_cloud(u, v)
    cloud_alpha = clamp(0.5 - d_cl / aa, 0.0, 1.0)
    if cloud_alpha <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)

    # Full-bleed sky-blue gradient with high contrast for both light & dark themes
    t_cl = clamp((v - 0.145) / 0.670, 0.0, 1.0)
    if t_cl < 0.45:
        cl_col = mix_rgb((125.0, 211.0, 252.0), (56.0, 189.0, 248.0), t_cl / 0.45)
    else:
        cl_col = mix_rgb((56.0, 189.0, 248.0), (2.0, 132.0, 199.0), (t_cl - 0.45) / 0.55)

    # Subtle top inner highlight + deeper lower contour so edge stays sharp on any wallpaper
    top_edge = smoothstep(-0.032, 0.0, d_cl) * clamp(1.0 - (v - 0.14) / 0.30, 0.0, 1.0)
    cl_col = mix_rgb(cl_col, (224.0, 242.0, 254.0), top_edge * 0.45)

    bottom_edge = smoothstep(-0.024, 0.0, d_cl) * clamp((v - 0.40) / 0.42, 0.0, 1.0)
    cl_col = mix_rgb(cl_col, (3.0, 105.0, 161.0), bottom_edge * 0.55)

    # Subtle micro-shadow behind the white sync arrows for extra depth
    cx, cy = 0.500, 0.585
    d_arrow_shadow = sd_sync_arrows(u, v - 0.014, cx, cy)
    shadow_cov = smoothstep(0.020, -0.010, d_arrow_shadow) * 0.35
    cl_col = mix_rgb(cl_col, (3.0, 89.0, 138.0), shadow_cov)

    # Crisp white bidirectional sync arrows
    d_arrows = sd_sync_arrows(u, v, cx, cy)
    arrow_cov = clamp(0.5 - d_arrows / aa, 0.0, 1.0)
    cl_col = mix_rgb(cl_col, (255.0, 255.0, 255.0), arrow_cov)

    return (cl_col[0], cl_col[1], cl_col[2], cloud_alpha * 255.0)


def render_rgba(size: int, supersample: int = 2) -> bytes:
    aa = 1.15 / size
    out = bytearray(size * size * 4)
    inv_ss = 1.0 / (supersample * supersample)
    for y in range(size):
        for x in range(size):
            ar = ag = ab = a_sum = 0.0
            for sy in range(supersample):
                v = (y + (sy + 0.5) / supersample) / size
                for sx in range(supersample):
                    u = (x + (sx + 0.5) / supersample) / size
                    r, g, b, a = sample_pixel(u, v, aa)
                    w = a / 255.0
                    ar += r * w
                    ag += g * w
                    ab += b * w
                    a_sum += a
            a_avg = a_sum * inv_ss
            w_avg = a_avg / 255.0
            if w_avg > 1e-4:
                r_out = int(clamp((ar * inv_ss) / w_avg + 0.5, 0.0, 255.0))
                g_out = int(clamp((ag * inv_ss) / w_avg + 0.5, 0.0, 255.0))
                b_out = int(clamp((ab * inv_ss) / w_avg + 0.5, 0.0, 255.0))
                a_out = int(clamp(a_avg + 0.5, 0.0, 255.0))
            else:
                r_out = g_out = b_out = a_out = 0
            idx = (y * size + x) * 4
            out[idx] = r_out
            out[idx + 1] = g_out
            out[idx + 2] = b_out
            out[idx + 3] = a_out
    return bytes(out)


def encode_png(size: int, rgba: bytes) -> bytes:
    stride = size * 4
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])
    compressed = zlib.compress(bytes(raw), level=9)

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", compressed) + chunk(b"IEND", b"")


def encode_ico_bmp_dib(size: int, rgba: bytes) -> bytes:
    bih = struct.pack("<IIIHHIIIIII", 40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0)
    xor_buf = bytearray(size * size * 4)
    row_stride = size * 4
    for y in range(size):
        src_y = size - 1 - y
        for x in range(size):
            si = (src_y * size + x) * 4
            di = y * row_stride + x * 4
            xor_buf[di] = rgba[si + 2]
            xor_buf[di + 1] = rgba[si + 1]
            xor_buf[di + 2] = rgba[si]
            xor_buf[di + 3] = rgba[si + 3]

    and_stride = ((size + 31) // 32) * 4
    and_buf = bytearray(and_stride * size)
    for y in range(size):
        src_y = size - 1 - y
        for x in range(size):
            if rgba[(src_y * size + x) * 4 + 3] == 0:
                and_buf[y * and_stride + (x // 8)] |= 1 << (7 - (x % 8))
    return bih + bytes(xor_buf) + bytes(and_buf)


def build_ico(entries: list[tuple[int, bytes, bool]]) -> bytes:
    payloads: list[tuple[int, bytes]] = []
    for size, rgba, use_png in entries:
        data = encode_png(size, rgba) if use_png else encode_ico_bmp_dib(size, rgba)
        payloads.append((size, data))

    header = struct.pack("<HHH", 0, 1, len(payloads))
    dir_entries = bytearray()
    offset = 6 + 16 * len(payloads)
    for size, data in payloads:
        dim = 0 if size >= 256 else size
        dir_entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    return header + bytes(dir_entries) + b"".join(d for _, d in payloads)


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    assets = root / "assets"
    assets.mkdir(parents=True, exist_ok=True)

    sizes = [16, 24, 32, 48, 64, 128, 256]
    rendered: dict[int, bytes] = {}
    for sz in sizes:
        ss = 4 if sz <= 64 else 2
        rendered[sz] = render_rgba(sz, supersample=ss)

    png_256 = encode_png(256, rendered[256])
    png_path = assets / "icon_256.png"
    png_path.write_bytes(png_256)

    ico_bytes = build_ico([(sz, rendered[sz], sz >= 128) for sz in sizes])
    ico_path = assets / "icon.ico"
    ico_path.write_bytes(ico_bytes)

    print(f"Generated {png_path} ({len(png_256)} bytes)")
    print(f"Generated {ico_path} ({len(ico_bytes)} bytes, {len(sizes)} sizes)")


if __name__ == "__main__":
    main()
