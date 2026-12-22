#!/usr/bin/env python3
"""
Artan Sans TrueType (.ttf) Family Builder (`tools/build_artan_sans.py`)

Derives Artan OS's default system typeface family from `assets/Fonts/Carlito.ttf`
(SIL Open Font License 1.1, no Reserved Font Name) in four coordinated weights:
  - `assets/Fonts/ArtanSansLight.ttf`    (weight 300 — Artan Sans Light)
  - `assets/Fonts/ArtanSans.ttf`         (weight 400 — Artan Sans)
  - `assets/Fonts/ArtanSansSemiBold.ttf` (weight 600 — Artan Sans SemiBold)
  - `assets/Fonts/ArtanSansBold.ttf`     (weight 700 — Artan Sans Bold)

Design properties:
  - Flat, modern, airy proportions (+7.5% width, balanced tracking).
  - Optical horizontal-dominant contour weight derivation (preserving baseline &
    cap-height alignment and counter openness across Light -> Bold).
  - C1-continuous quadratic Bezier corner-fillet softening on sharp stem corners.
  - Full ASCII, Latin-1, complete Turkish UTF-8 (`ç Ç ğ Ğ ı İ ö Ö ş Ş ü Ü`),
    UI/math symbols, plus custom weight-matched `₺` (Turkish Lira) & `✓` (Checkmark).

Licensed under SIL Open Font License 1.1 (see `assets/Fonts/OFL.txt`).
"""

from __future__ import annotations

import math
import struct
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC_TTF = ROOT / "assets" / "Fonts" / "Carlito.ttf"
FONTS_DIR = ROOT / "assets" / "Fonts"

FILLET_MAX_RATIO = 0.34


@dataclass(frozen=True)
class VariantSpec:
    filename: str
    family_name: str
    subfamily: str
    full_name: str
    ps_name: str
    weight_class: int
    fs_selection: int
    mac_style: int
    scale_x: float
    extra_lsb: int
    extra_advance: int
    offset_x: float
    offset_y: float
    fillet_radius: float
    synth_stroke: float


VARIANTS: tuple[VariantSpec, ...] = (
    VariantSpec(
        filename="ArtanSansLight.ttf",
        family_name="Artan Sans",
        subfamily="Light",
        full_name="Artan Sans Light",
        ps_name="ArtanSans-Light",
        weight_class=300,
        fs_selection=0x0040,  # REGULAR
        mac_style=0,
        scale_x=1.075,
        extra_lsb=14,
        extra_advance=26,
        offset_x=-15.0,
        offset_y=-7.0,
        fillet_radius=34.0,
        synth_stroke=0.84,
    ),
    VariantSpec(
        filename="ArtanSans.ttf",
        family_name="Artan Sans",
        subfamily="Regular",
        full_name="Artan Sans",
        ps_name="ArtanSans-Regular",
        weight_class=400,
        fs_selection=0x0040,  # REGULAR
        mac_style=0,
        scale_x=1.075,
        extra_lsb=12,
        extra_advance=24,
        offset_x=0.0,
        offset_y=0.0,
        fillet_radius=38.0,
        synth_stroke=1.00,
    ),
    VariantSpec(
        filename="ArtanSansMedium.ttf",
        family_name="Artan Sans",
        subfamily="Medium",
        full_name="Artan Sans Medium",
        ps_name="ArtanSans-Medium",
        weight_class=500,
        fs_selection=0x0040,
        mac_style=0,
        scale_x=1.078,
        extra_lsb=14,
        extra_advance=32,
        offset_x=11.0,
        offset_y=5.0,
        fillet_radius=40.0,
        synth_stroke=1.10,
    ),
    VariantSpec(
        filename="ArtanSansSemiBold.ttf",
        family_name="Artan Sans",
        subfamily="SemiBold",
        full_name="Artan Sans SemiBold",
        ps_name="ArtanSans-SemiBold",
        weight_class=600,
        fs_selection=0x0040,
        mac_style=0,
        scale_x=1.080,
        extra_lsb=16,
        extra_advance=42,
        offset_x=22.0,
        offset_y=10.0,
        fillet_radius=42.0,
        synth_stroke=1.20,
    ),
    VariantSpec(
        filename="ArtanSansBold.ttf",
        family_name="Artan Sans",
        subfamily="Bold",
        full_name="Artan Sans Bold",
        ps_name="ArtanSans-Bold",
        weight_class=700,
        fs_selection=0x0020,  # BOLD
        mac_style=1,
        scale_x=1.085,
        extra_lsb=20,
        extra_advance=64,
        offset_x=42.0,
        offset_y=18.0,
        fillet_radius=44.0,
        synth_stroke=1.40,
    ),
)


def u16(b: bytes, o: int) -> int:
    return struct.unpack_from(">H", b, o)[0]


def i16(b: bytes, o: int) -> int:
    return struct.unpack_from(">h", b, o)[0]


def u32(b: bytes, o: int) -> int:
    return struct.unpack_from(">I", b, o)[0]


def parse_sfnt_tables(data: bytes) -> dict[bytes, bytes]:
    num_tables = u16(data, 4)
    tables: dict[bytes, bytes] = {}
    for i in range(num_tables):
        rec = 12 + i * 16
        tag = data[rec : rec + 4]
        off = u32(data, rec + 8)
        ln = u32(data, rec + 12)
        tables[tag] = data[off : off + ln]
    return tables


def parse_cmap_format4(cmap_data: bytes) -> dict[int, int]:
    num_sub = u16(cmap_data, 2)
    best_off = None
    for i in range(num_sub):
        rec = 4 + i * 8
        pid, eid, off = struct.unpack_from(">HHI", cmap_data, rec)
        fmt = u16(cmap_data, off)
        if fmt == 4 and ((pid == 3 and eid in (1, 10)) or pid == 0):
            best_off = off
            if pid == 3 and eid == 1:
                break
    if best_off is None:
        raise RuntimeError("No Format 4 Unicode cmap subtable found")

    sub = cmap_data[best_off:]
    seg_count = u16(sub, 6) // 2
    end_off = 14
    start_off = end_off + seg_count * 2 + 2
    delta_off = start_off + seg_count * 2
    range_off = delta_off + seg_count * 2

    mapping: dict[int, int] = {}
    for s in range(seg_count):
        end_c = u16(sub, end_off + s * 2)
        start_c = u16(sub, start_off + s * 2)
        id_delta = i16(sub, delta_off + s * 2)
        id_range = u16(sub, range_off + s * 2)
        if start_c == 0xFFFF and end_c == 0xFFFF:
            break
        for cp in range(start_c, end_c + 1):
            if id_range == 0:
                gid = (cp + id_delta) & 0xFFFF
            else:
                ro = range_off + s * 2 + id_range + (cp - start_c) * 2
                if ro + 2 <= len(sub):
                    g = u16(sub, ro)
                    gid = ((g + id_delta) & 0xFFFF) if g != 0 else 0
                else:
                    gid = 0
            if gid != 0:
                mapping[cp] = gid
    return mapping


def parse_loca(loca_data: bytes, num_glyphs: int, is_long: bool) -> list[int]:
    offs: list[int] = []
    if is_long:
        for i in range(num_glyphs + 1):
            offs.append(u32(loca_data, i * 4))
    else:
        for i in range(num_glyphs + 1):
            offs.append(u16(loca_data, i * 2) * 2)
    return offs


def parse_hmtx(hmtx_data: bytes, num_hmetrics: int, num_glyphs: int) -> list[tuple[int, int]]:
    metrics: list[tuple[int, int]] = []
    last_adv = 0
    for i in range(num_hmetrics):
        adv, lsb = struct.unpack_from(">Hh", hmtx_data, i * 4)
        metrics.append((adv, lsb))
        last_adv = adv
    off = num_hmetrics * 4
    for i in range(num_hmetrics, num_glyphs):
        lsb = i16(hmtx_data, off + (i - num_hmetrics) * 2) if off + (i - num_hmetrics) * 2 + 2 <= len(hmtx_data) else 0
        metrics.append((last_adv, lsb))
    return metrics


def decode_simple_glyph(raw: bytes) -> list[list[tuple[int, int, bool]]]:
    n_contours = i16(raw, 0)
    if n_contours <= 0:
        return []
    ends = [u16(raw, 10 + i * 2) for i in range(n_contours)]
    n_pts = ends[-1] + 1
    inst_len_off = 10 + n_contours * 2
    inst_len = u16(raw, inst_len_off)
    pos = inst_len_off + 2 + inst_len

    flags: list[int] = []
    while len(flags) < n_pts:
        fl = raw[pos]
        pos += 1
        flags.append(fl)
        if fl & 0x08:
            rep = raw[pos]
            pos += 1
            flags.extend([fl] * rep)

    xs: list[int] = []
    cur = 0
    for fl in flags:
        if fl & 0x02:
            d = raw[pos]
            pos += 1
            cur += d if (fl & 0x10) else -d
        elif not (fl & 0x10):
            cur += i16(raw, pos)
            pos += 2
        xs.append(cur)

    ys: list[int] = []
    cur = 0
    for fl in flags:
        if fl & 0x04:
            d = raw[pos]
            pos += 1
            cur += d if (fl & 0x20) else -d
        elif not (fl & 0x20):
            cur += i16(raw, pos)
            pos += 2
        ys.append(cur)

    contours: list[list[tuple[int, int, bool]]] = []
    start = 0
    for end in ends:
        c = [(xs[i], ys[i], bool(flags[i] & 0x01)) for i in range(start, end + 1)]
        contours.append(c)
        start = end + 1
    return contours


def parse_compound_glyph(raw: bytes) -> list[tuple[int, int, int, int, tuple[int, ...] | None]]:
    pos = 10
    comps = []
    while True:
        flags, gid = struct.unpack_from(">HH", raw, pos)
        pos += 4
        if flags & 0x0001:
            if flags & 0x0002:
                a1, a2 = struct.unpack_from(">hh", raw, pos)
            else:
                a1, a2 = struct.unpack_from(">HH", raw, pos)
            pos += 4
        else:
            if flags & 0x0002:
                a1, a2 = struct.unpack_from(">bb", raw, pos)
            else:
                a1, a2 = struct.unpack_from(">BB", raw, pos)
            pos += 2

        xf = None
        if flags & 0x0008:
            xf = struct.unpack_from(">h", raw, pos)
            pos += 2
        elif flags & 0x0040:
            xf = struct.unpack_from(">hh", raw, pos)
            pos += 4
        elif flags & 0x0080:
            xf = struct.unpack_from(">hhhh", raw, pos)
            pos += 8

        comps.append((flags & ~0x0100, gid, a1, a2, xf))
        if not (flags & 0x0020):
            break
    return comps


def signed_area(pts: list[tuple[float, float, bool]]) -> float:
    n = len(pts)
    s = 0.0
    for i in range(n):
        x0, y0, _ = pts[i]
        x1, y1, _ = pts[(i + 1) % n]
        s += x0 * y1 - x1 * y0
    return 0.5 * s


def offset_contour_weight(
    pts: list[tuple[float, float, bool]],
    ox: float,
    oy: float,
) -> list[tuple[float, float, bool]]:
    """
    Optically offsets a TrueType contour outward along its miter-clamped vertex normals.
    In TrueType Y-up coordinates, outer contours are clockwise (area < 0) and inner counter
    holes are counter-clockwise (area > 0), so `n = (-dy/L, +dx/L)` uniformly thickens stems
    for positive `(ox, oy)` and lightens stems for negative `(ox, oy)`!
    """
    n = len(pts)
    if n < 3 or (abs(ox) < 0.1 and abs(oy) < 0.1):
        return pts

    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    cw = max(xs) - min(xs)
    ch = max(ys) - min(ys)
    area = signed_area(pts)
    is_hole = area > 0.0

    # Gently protect narrow counters (when bolding) and tiny dots/stems (when lightening)
    eff_ox = ox
    eff_oy = oy
    if is_hole and ox > 0.0:
        cap_x = max(0.0, cw * 0.22)
        cap_y = max(0.0, ch * 0.18)
        eff_ox = min(eff_ox, cap_x)
        eff_oy = min(eff_oy, cap_y)
    elif (not is_hole) and ox < 0.0:
        cap_x = max(0.0, cw * 0.14)
        cap_y = max(0.0, ch * 0.12)
        eff_ox = max(eff_ox, -cap_x)
        eff_oy = max(eff_oy, -cap_y)

    out: list[tuple[float, float, bool]] = []
    for i in range(n):
        cx, cy, con = pts[i]
        # Walk backwards / forwards to find non-degenerate tangent neighbors
        px, py = pts[(i - 1) % n][0], pts[(i - 1) % n][1]
        for step in range(2, min(n, 5)):
            if math.hypot(cx - px, cy - py) >= 1.0:
                break
            px, py = pts[(i - step) % n][0], pts[(i - step) % n][1]

        nx, ny = pts[(i + 1) % n][0], pts[(i + 1) % n][1]
        for step in range(2, min(n, 5)):
            if math.hypot(nx - cx, ny - cy) >= 1.0:
                break
            nx, ny = pts[(i + step) % n][0], pts[(i + step) % n][1]

        d1x, d1y = cx - px, cy - py
        d2x, d2y = nx - cx, ny - cy
        l1 = math.hypot(d1x, d1y)
        l2 = math.hypot(d2x, d2y)
        if l1 < 1e-3 or l2 < 1e-3:
            out.append((cx, cy, con))
            continue

        # Left-hand normal `(-dy/L, +dx/L)` points outward on CW outer contours & inward on CCW holes
        n1x, n1y = -d1y / l1, d1x / l1
        n2x, n2y = -d2y / l2, d2x / l2
        bx, by = n1x + n2x, n1y + n2y
        bl = math.hypot(bx, by)
        if bl < 1e-3:
            vnx, vny = n1x, n1y
            miter = 1.0
        else:
            vnx, vny = bx / bl, by / bl
            dot = max(0.55, vnx * n1x + vny * n1y)
            miter = min(1.38, 1.0 / dot)

        # Shift horizontally by `eff_ox`, vertically by `eff_oy` (keeping baseline grounded!)
        out.append((cx + vnx * eff_ox * miter, cy + vny * eff_oy * miter, con))
    return out


def refine_contour(
    pts: list[tuple[int, int, bool]],
    spec: VariantSpec,
) -> list[tuple[int, int, bool]]:
    """Applies horizontal proportion scaling, optical weight offset, and soft-corner Bezier fillets."""
    scaled: list[tuple[float, float, bool]] = []
    for x, y, on in pts:
        nx = x * spec.scale_x + spec.extra_lsb
        ny = float(y)
        if not scaled or (abs(nx - scaled[-1][0]) > 0.5 or abs(ny - scaled[-1][1]) > 0.5 or on != scaled[-1][2]):
            scaled.append((nx, ny, on))
    if len(scaled) > 1 and abs(scaled[0][0] - scaled[-1][0]) < 0.5 and abs(scaled[0][1] - scaled[-1][1]) < 0.5:
        scaled.pop()

    # Step 1: Optical weight adjustment (Light / Regular / SemiBold / Bold)
    weighted = offset_contour_weight(scaled, spec.offset_x, spec.offset_y)

    n = len(weighted)
    if n < 3:
        return [(int(round(x)), int(round(y)), on) for x, y, on in weighted]

    # Step 2: C1-continuous quadratic Bezier corner softening
    out: list[tuple[int, int, bool]] = []
    for i in range(n):
        px, py, pon = weighted[(i - 1) % n]
        cx, cy, con = weighted[i]
        nx, ny, non = weighted[(i + 1) % n]

        if con and pon and non:
            v1x, v1y = px - cx, py - cy
            v2x, v2y = nx - cx, ny - cy
            l1 = math.hypot(v1x, v1y)
            l2 = math.hypot(v2x, v2y)
            if l1 >= 24.0 and l2 >= 24.0:
                cos_a = max(-1.0, min(1.0, (v1x * v2x + v1y * v2y) / (l1 * l2)))
                ang_deg = math.degrees(math.acos(cos_a))
                if 25.0 <= ang_deg <= 148.0:
                    r = min(spec.fillet_radius, FILLET_MAX_RATIO * min(l1, l2))
                    if r >= 8.0:
                        ax = cx + (v1x / l1) * r
                        ay = cy + (v1y / l1) * r
                        bx = cx + (v2x / l2) * r
                        by = cy + (v2y / l2) * r
                        out.append((int(round(ax)), int(round(ay)), True))
                        out.append((int(round(cx)), int(round(cy)), False))
                        out.append((int(round(bx)), int(round(by)), True))
                        continue

        out.append((int(round(cx)), int(round(cy)), con))

    clean: list[tuple[int, int, bool]] = []
    for p in out:
        if not clean or p[0] != clean[-1][0] or p[1] != clean[-1][1]:
            clean.append(p)
    if len(clean) > 1 and clean[0][0] == clean[-1][0] and clean[0][1] == clean[-1][1]:
        clean.pop()
    return clean


def encode_simple_glyph(contours: list[list[tuple[int, int, bool]]]) -> tuple[bytes, tuple[int, int, int, int]]:
    contours = [c for c in contours if len(c) >= 2]
    if not contours:
        return b"", (0, 0, 0, 0)

    all_pts: list[tuple[int, int, bool]] = []
    ends: list[int] = []
    for c in contours:
        all_pts.extend(c)
        ends.append(len(all_pts) - 1)

    xs = [p[0] for p in all_pts]
    ys = [p[1] for p in all_pts]
    xmin, ymin, xmax, ymax = min(xs), min(ys), max(xs), max(ys)

    flags_buf = bytearray()
    x_buf = bytearray()
    y_buf = bytearray()
    prev_x = 0
    prev_y = 0

    for x, y, on in all_pts:
        dx = x - prev_x
        dy = y - prev_y
        prev_x, prev_y = x, y
        fl = 0x01 if on else 0x00

        if dx == 0:
            fl |= 0x10
        elif -255 <= dx <= 255:
            fl |= 0x02 | (0x10 if dx > 0 else 0)
            x_buf.append(abs(dx))
        else:
            x_buf.extend(struct.pack(">h", dx))

        if dy == 0:
            fl |= 0x20
        elif -255 <= dy <= 255:
            fl |= 0x04 | (0x20 if dy > 0 else 0)
            y_buf.append(abs(dy))
        else:
            y_buf.extend(struct.pack(">h", dy))

        flags_buf.append(fl)

    header = struct.pack(">hhhhh", len(contours), xmin, ymin, xmax, ymax)
    end_bytes = b"".join(struct.pack(">H", e) for e in ends)
    inst_len = struct.pack(">H", 0)
    raw = header + end_bytes + inst_len + bytes(flags_buf) + bytes(x_buf) + bytes(y_buf)
    while len(raw) % 4 != 0:
        raw += b"\x00"
    return raw, (xmin, ymin, xmax, ymax)


def encode_compound_glyph(
    comps: list[tuple[int, int, int, int, tuple[int, ...] | None]],
    gid_map: dict[int, int],
    bbox: tuple[int, int, int, int],
    scale_x: float,
) -> bytes:
    xmin, ymin, xmax, ymax = bbox
    out = bytearray(struct.pack(">hhhhh", -1, xmin, ymin, xmax, ymax))
    for idx, (flags, old_gid, a1, a2, xf) in enumerate(comps):
        new_gid = gid_map[old_gid]
        fl = flags & ~(0x0020 | 0x0001 | 0x0100)
        if idx + 1 < len(comps):
            fl |= 0x0020
        if fl & 0x0002:
            a1 = int(round(a1 * scale_x))
            fl |= 0x0001
            out.extend(struct.pack(">HHhh", fl, new_gid, a1, a2))
        else:
            fl |= 0x0001
            out.extend(struct.pack(">HHHH", fl, new_gid, a1 & 0xFFFF, a2 & 0xFFFF))
        if xf is not None:
            for v in xf:
                out.extend(struct.pack(">h", v))
    while len(out) % 4 != 0:
        out.append(0)
    return bytes(out)


def synth_turkish_lira(spec: VariantSpec) -> tuple[bytes, int, int, tuple[int, int, int, int]]:
    """Weight-matched modern Artan Sans Turkish Lira (`₺`, U+20BA) glyph in 2048 UPM."""
    w_s = int(round(155 * spec.synth_stroke))
    w_b = int(round(135 * spec.synth_stroke))
    stem = [
        (310, 1460, True),
        (310 + w_s, 1460, True),
        (310 + w_s, 195, True),
        (615, 215, False),
        (795, 360, True),
        (905, 520, False),
        (945, 760, True),
        (945 + int(round(140 * spec.synth_stroke)), 760, True),
        (1055 + int(round(20 * (spec.synth_stroke - 1.0))), 450, False),
        (910, 220, True),
        (720, 40, False),
        (410, 10, True),
        (310, 10, True),
    ]
    bar1 = [(130, 860, True), (130, 860 + w_b, True), (860, 1080 + w_b, True), (860, 1080, True)]
    bar2 = [(130, 580, True), (130, 580 + w_b, True), (860, 800 + w_b, True), (860, 800, True)]
    flat_spec = VariantSpec(
        filename="", family_name="", subfamily="", full_name="", ps_name="",
        weight_class=spec.weight_class, fs_selection=0, mac_style=0,
        scale_x=1.0, extra_lsb=0, extra_advance=0, offset_x=0.0, offset_y=0.0,
        fillet_radius=32.0, synth_stroke=spec.synth_stroke,
    )
    contours = [refine_contour(c, flat_spec) for c in (stem, bar1, bar2)]
    raw, bbox = encode_simple_glyph(contours)
    return raw, 1220 + spec.extra_advance, bbox[0], bbox


def synth_checkmark(spec: VariantSpec) -> tuple[bytes, int, int, tuple[int, int, int, int]]:
    """Weight-matched modern soft-corner Artan Sans checkmark (`✓`, U+2713) glyph in 2048 UPM."""
    t = int(round(120 * spec.synth_stroke))
    chk = [
        (170, 620, True),
        (170 + t, 620 + t, True),
        (575, 400, True),
        (1265, 1340, True),
        (1265 + t, 1340 - int(round(t * 0.85)), True),
        (595, 150, True),
    ]
    flat_spec = VariantSpec(
        filename="", family_name="", subfamily="", full_name="", ps_name="",
        weight_class=spec.weight_class, fs_selection=0, mac_style=0,
        scale_x=1.0, extra_lsb=0, extra_advance=0, offset_x=0.0, offset_y=0.0,
        fillet_radius=34.0, synth_stroke=spec.synth_stroke,
    )
    raw, bbox = encode_simple_glyph([refine_contour(chk, flat_spec)])
    return raw, 1540 + spec.extra_advance, bbox[0], bbox


def build_cmap_format4(cp_to_gid: dict[int, int]) -> bytes:
    cps = sorted(cp for cp in cp_to_gid if 0 <= cp <= 0xFFFE)
    segs: list[tuple[int, int, int]] = []
    i = 0
    while i < len(cps):
        start = cps[i]
        start_gid = cp_to_gid[start]
        end = start
        while i + 1 < len(cps) and cps[i + 1] == end + 1 and cp_to_gid[cps[i + 1]] == start_gid + (cps[i + 1] - start):
            i += 1
            end = cps[i]
        delta = (start_gid - start) & 0xFFFF
        segs.append((start, end, delta))
        i += 1
    segs.append((0xFFFF, 0xFFFF, 1))

    seg_count = len(segs)
    seg_count_x2 = seg_count * 2
    entry_sel = int(math.floor(math.log2(seg_count)))
    search_range = (1 << entry_sel) * 2
    range_shift = seg_count_x2 - search_range

    sub_body = bytearray()
    sub_body.extend(b"".join(struct.pack(">H", s[1]) for s in segs))
    sub_body.extend(struct.pack(">H", 0))
    sub_body.extend(b"".join(struct.pack(">H", s[0]) for s in segs))
    sub_body.extend(b"".join(struct.pack(">H", s[2]) for s in segs))
    sub_body.extend(b"\x00\x00" * seg_count)

    sub_len = 14 + len(sub_body)
    sub = struct.pack(">HHHHHHH", 4, sub_len, 0, seg_count_x2, search_range, entry_sel, range_shift) + bytes(sub_body)

    sub_off = 4 + 2 * 8
    hdr = struct.pack(">HH", 0, 2)
    rec0 = struct.pack(">HHI", 0, 3, sub_off)
    rec1 = struct.pack(">HHI", 3, 1, sub_off)
    return hdr + rec0 + rec1 + sub


def build_name_table(spec: VariantSpec) -> bytes:
    records_txt = [
        (0, "Copyright (c) 2026 Artan OS Contributors; derived from Carlito (SIL OFL 1.1)."),
        (1, spec.full_name),
        (2, spec.subfamily),
        (3, f"ArtanOS-{spec.ps_name}-1.0.0.2701"),
        (4, spec.full_name),
        (5, "Version 1.0.0.2701"),
        (6, spec.ps_name),
        (8, "Artan OS Project"),
        (9, "Artan OS Design Team (based on Carlito by Lukasz Dziedzic)"),
        (10, f"Modern flat soft-rounded sans-serif ({spec.subfamily}) for Artan OS."),
        (13, "SIL Open Font License, Version 1.1"),
        (14, "https://openfontlicense.org"),
        (16, spec.family_name),
        (17, spec.subfamily),
    ]
    storage = bytearray()
    recs = bytearray()
    for nid, txt in sorted(records_txt, key=lambda x: x[0]):
        enc = txt.encode("utf-16-be")
        off = len(storage)
        storage.extend(enc)
        recs.extend(struct.pack(">HHHHHH", 3, 1, 0x0409, nid, len(enc), off))
    str_off = 6 + len(recs)
    return struct.pack(">HHH", 0, len(records_txt), str_off) + bytes(recs) + bytes(storage)


def ttf_checksum(table: bytes) -> int:
    pad = (4 - (len(table) % 4)) % 4
    padded = table + (b"\x00" * pad)
    total = 0
    for i in range(0, len(padded), 4):
        total = (total + u32(padded, i)) & 0xFFFFFFFF
    return total


def assemble_sfnt(tables: dict[bytes, bytes]) -> bytes:
    tags = sorted(tables.keys())
    num = len(tags)
    entry_sel = int(math.floor(math.log2(num)))
    search_range = (1 << entry_sel) * 16
    range_shift = num * 16 - search_range

    header = struct.pack(">IHHHH", 0x00010000, num, search_range, entry_sel, range_shift)
    offset = 12 + num * 16
    directory = bytearray()
    body = bytearray()
    head_offset = 0

    for tag in tags:
        raw = tables[tag]
        if tag == b"head":
            raw = raw[:8] + b"\x00\x00\x00\x00" + raw[12:]
            head_offset = offset
        csum = ttf_checksum(raw)
        directory.extend(tag)
        directory.extend(struct.pack(">III", csum, offset, len(raw)))
        body.extend(raw)
        pad = (4 - (len(raw) % 4)) % 4
        body.extend(b"\x00" * pad)
        offset += len(raw) + pad

    font = bytearray(header + directory + body)
    whole_csum = ttf_checksum(bytes(font))
    adj = (0xB1B0AFBA - whole_csum) & 0xFFFFFFFF
    struct.pack_into(">I", font, head_offset + 8, adj)
    return bytes(font)


def build_variant(src: dict[bytes, bytes], spec: VariantSpec) -> None:
    head = src[b"head"]
    hhea = src[b"hhea"]
    maxp = src[b"maxp"]
    os2 = bytearray(src[b"OS/2"])
    hmtx = src[b"hmtx"]
    loca = src[b"loca"]
    glyf = src[b"glyf"]

    upm = u16(head, 18)
    loca_long = i16(head, 50) != 0
    num_glyphs = u16(maxp, 4)
    num_hmetrics = u16(hhea, 34)
    src_cmap = parse_cmap_format4(src[b"cmap"])
    src_loca = parse_loca(loca, num_glyphs, loca_long)
    src_hmtx = parse_hmtx(hmtx, num_hmetrics, num_glyphs)

    desired_cps: list[int] = []
    desired_cps.extend(range(0x0020, 0x007F))
    desired_cps.extend(range(0x00A0, 0x0100))
    desired_cps.extend(range(0x0100, 0x0180))
    desired_cps.extend([
        0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026,
        0x20AC, 0x20BA, 0x2122, 0x2190, 0x2191, 0x2192, 0x2193,
        0x2212, 0x221A, 0x221E, 0x2248, 0x2260, 0x2264, 0x2265,
        0x2713, 0x2715,
    ])

    needed_gids: list[int] = [0]
    seen_gids: set[int] = {0}
    queue: list[int] = []

    def enqueue(g: int) -> None:
        if 0 <= g < num_glyphs and g not in seen_gids:
            seen_gids.add(g)
            needed_gids.append(g)
            queue.append(g)

    for cp in desired_cps:
        if cp in src_cmap:
            enqueue(src_cmap[cp])

    while queue:
        g = queue.pop(0)
        g0, g1 = src_loca[g], src_loca[g + 1]
        if g1 > g0 + 10:
            raw = glyf[g0:g1]
            if i16(raw, 0) < 0:
                for _, cg, _, _, _ in parse_compound_glyph(raw):
                    enqueue(cg)

    gid_map: dict[int, int] = {old_g: new_g for new_g, old_g in enumerate(needed_gids)}
    new_glyf_entries: list[bytes] = []
    new_metrics: list[tuple[int, int]] = []
    global_xmin, global_ymin, global_xmax, global_ymax = 32767, 32767, -32768, -32768
    max_pts = 0
    max_contours = 0
    max_comp_elems = 0
    max_adv = 0

    for old_g in needed_gids:
        g0, g1 = src_loca[old_g], src_loca[old_g + 1]
        old_adv, old_lsb = src_hmtx[old_g]
        new_adv = int(round(old_adv * spec.scale_x)) + (spec.extra_advance if old_adv > 0 else 0)
        new_lsb = int(round(old_lsb * spec.scale_x)) + (spec.extra_lsb if old_adv > 0 else 0)

        if g1 <= g0:
            new_glyf_entries.append(b"")
            new_metrics.append((new_adv, new_lsb))
            max_adv = max(max_adv, new_adv)
            continue

        raw = glyf[g0:g1]
        n_c = i16(raw, 0)
        if n_c >= 0:
            contours = decode_simple_glyph(raw)
            refined = [refine_contour(c, spec) for c in contours]
            encoded, (xmin, ymin, xmax, ymax) = encode_simple_glyph(refined)
            if encoded:
                global_xmin = min(global_xmin, xmin)
                global_ymin = min(global_ymin, ymin)
                global_xmax = max(global_xmax, xmax)
                global_ymax = max(global_ymax, ymax)
                max_pts = max(max_pts, sum(len(c) for c in refined))
                max_contours = max(max_contours, len(refined))
                new_lsb = xmin
            new_glyf_entries.append(encoded)
            new_metrics.append((new_adv, new_lsb))
        else:
            comps = parse_compound_glyph(raw)
            max_comp_elems = max(max_comp_elems, len(comps))
            ox0, oy0, ox1, oy1 = struct.unpack_from(">hhhh", raw, 2)
            pad_x = int(round(max(0.0, spec.offset_x)))
            pad_y = int(round(max(0.0, spec.offset_y)))
            bbox = (
                int(round(ox0 * spec.scale_x)) + spec.extra_lsb - pad_x,
                oy0 - pad_y,
                int(round(ox1 * spec.scale_x)) + spec.extra_lsb + pad_x,
                oy1 + pad_y,
            )
            global_xmin = min(global_xmin, bbox[0])
            global_ymin = min(global_ymin, bbox[1])
            global_xmax = max(global_xmax, bbox[2])
            global_ymax = max(global_ymax, bbox[3])
            encoded = encode_compound_glyph(comps, gid_map, bbox, spec.scale_x)
            new_glyf_entries.append(encoded)
            new_metrics.append((new_adv, bbox[0]))

        max_adv = max(max_adv, new_adv)

    new_cmap_dict: dict[int, int] = {}
    for cp in desired_cps:
        if cp in src_cmap and src_cmap[cp] in gid_map:
            new_cmap_dict[cp] = gid_map[src_cmap[cp]]

    if 0x20BA not in new_cmap_dict:
        raw, adv, lsb, _ = synth_turkish_lira(spec)
        new_cmap_dict[0x20BA] = len(new_glyf_entries)
        new_glyf_entries.append(raw)
        new_metrics.append((adv, lsb))
        max_adv = max(max_adv, adv)

    if 0x2713 not in new_cmap_dict:
        raw, adv, lsb, _ = synth_checkmark(spec)
        new_cmap_dict[0x2713] = len(new_glyf_entries)
        new_glyf_entries.append(raw)
        new_metrics.append((adv, lsb))
        max_adv = max(max_adv, adv)

    total_glyphs = len(new_glyf_entries)

    glyf_out = bytearray()
    loca_out = bytearray()
    for entry in new_glyf_entries:
        loca_out.extend(struct.pack(">I", len(glyf_out)))
        glyf_out.extend(entry)
    loca_out.extend(struct.pack(">I", len(glyf_out)))

    hmtx_out = bytearray()
    for adv, lsb in new_metrics:
        hmtx_out.extend(struct.pack(">Hh", adv & 0xFFFF, max(-32768, min(32767, lsb))))

    head_out = bytearray(head)
    struct.pack_into(">hhhh", head_out, 36, global_xmin, global_ymin, global_xmax, global_ymax)
    struct.pack_into(">H", head_out, 44, spec.mac_style)
    struct.pack_into(">h", head_out, 50, 1)

    hhea_out = bytearray(hhea)
    struct.pack_into(">H", hhea_out, 10, max_adv & 0xFFFF)
    struct.pack_into(">H", hhea_out, 34, total_glyphs)

    # Update OS/2 usWeightClass & fsSelection
    if len(os2) >= 64:
        struct.pack_into(">H", os2, 4, spec.weight_class)
        struct.pack_into(">H", os2, 62, spec.fs_selection)

    maxp_out = bytearray(maxp[:32])
    struct.pack_into(
        ">HHHHHHHH",
        maxp_out,
        4,
        total_glyphs,
        max(max_pts, 64),
        max(max_contours, 8),
        max(max_pts * 2, 128),
        max(max_contours * 2, 16),
        2,
        0,
        0,
    )
    struct.pack_into(">HH", maxp_out, 28, max(max_comp_elems, 4), 2)

    post_out = struct.pack(">IiiHIIII", 0x00030000, 0, -205, 102, 0, 0, 0, 0)

    out_tables = {
        b"OS/2": bytes(os2),
        b"cmap": build_cmap_format4(new_cmap_dict),
        b"glyf": bytes(glyf_out),
        b"head": bytes(head_out),
        b"hhea": bytes(hhea_out),
        b"hmtx": bytes(hmtx_out),
        b"loca": bytes(loca_out),
        b"maxp": bytes(maxp_out),
        b"name": build_name_table(spec),
        b"post": post_out,
    }

    ttf_bytes = assemble_sfnt(out_tables)
    out_path = FONTS_DIR / spec.filename
    out_path.write_bytes(ttf_bytes)
    print(
        f"[ArtanSans] Generated {out_path.name:<24} ({len(ttf_bytes):>6,} B, "
        f"weight={spec.weight_class}, {total_glyphs} glyphs, UPM={upm})"
    )


def main() -> int:
    src = parse_sfnt_tables(SRC_TTF.read_bytes())
    for spec in VARIANTS:
        build_variant(src, spec)
    return 0


if __name__ == "__main__":
    sys.exit(main())
