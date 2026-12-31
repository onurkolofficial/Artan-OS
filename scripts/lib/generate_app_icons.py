#!/usr/bin/env python3
"""Generate unified 128x128 (4x supersampled from 512x512) Artan OS squircle app icons.

Produces 16 visually cohesive rounded-square gradient app tiles in ``assets/Icons/tile_*.png``
and syncs each matching ``apps/artan_*/assets/icon.png`` so Launcher, Dock, Desktop shortcuts,
File Manager, and embedded ``.artapp`` packages share one crisp Artan OS design language.
"""

from __future__ import annotations

import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent.parent
ICONS_DIR = ROOT / "assets" / "Icons"

S = 512  # 4x supersampling canvas
OUT = 128  # Final high-DPI icon size
WHITE = (255, 255, 255, 255)
WHITE_SOFT = (255, 255, 255, 195)
SHADOW_COL = (0, 0, 0, 72)


def hex_rgb(h: str) -> tuple[int, int, int]:
    h = h.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def make_squircle_base(top_hex: str, bot_hex: str) -> Image.Image:
    """Create a 512x512 Artan OS squircle tile with smooth diagonal gradient & top sheen."""
    c1 = hex_rgb(top_hex)
    c2 = hex_rgb(bot_hex)
    margin = 24
    radius = 112

    # 1. Diagonal gradient background
    grad = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    px = grad.load()
    denom = float((S - 1) * 1.45)
    for y in range(S):
        yf = y * 0.95
        for x in range(S):
            t = min(1.0, max(0.0, (x * 0.50 + yf) / denom))
            r = int(c1[0] + (c2[0] - c1[0]) * t + 0.5)
            g = int(c1[1] + (c2[1] - c1[1]) * t + 0.5)
            b = int(c1[2] + (c2[2] - c1[2]) * t + 0.5)
            px[x, y] = (r, g, b, 255)

    # 2. Smooth squircle mask
    mask = Image.new("L", (S, S), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([margin, margin, S - margin, S - margin], radius=radius, fill=255)

    base = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    base.paste(grad, (0, 0), mask)

    # 3. Soft upper glass sheen
    sheen = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sd = ImageDraw.Draw(sheen)
    sd.ellipse([-60, -190, S + 60, int(S * 0.54)], fill=(255, 255, 255, 36))
    sheen = sheen.filter(ImageFilter.GaussianBlur(12))
    sheen_masked = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sheen_masked.paste(sheen, (0, 0), mask)
    base = Image.alpha_composite(base, sheen_masked)

    # 4. Subtle bottom depth vignette & top luminous rim
    rim = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    rd = ImageDraw.Draw(rim)
    rd.rounded_rectangle(
        [margin + 2, margin + 2, S - margin - 2, S - margin - 2],
        radius=radius - 2,
        outline=(255, 255, 255, 64),
        width=5,
    )
    rim_clipped = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    rim_clipped.paste(rim, (0, 0), mask)
    base = Image.alpha_composite(base, rim_clipped)
    return base


def compose_glyph(base: Image.Image, draw_fn) -> Image.Image:
    """Draw glyph onto a transparent layer, add crisp drop shadow, composite, and LANCZOS to 128px."""
    glyph = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_fn(ImageDraw.Draw(glyph))

    # Drop shadow derived directly from glyph alpha
    alpha = glyph.getchannel("A")
    shadow_alpha = alpha.filter(ImageFilter.GaussianBlur(10))
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    shadow_solid = Image.new("RGBA", (S, S), (0, 0, 0, 88))
    shadow.paste(shadow_solid, (0, 10), shadow_alpha)

    # Mask shadow inside squircle
    mask = base.getchannel("A")
    shadow_masked = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    shadow_masked.paste(shadow, (0, 0), mask)

    out = Image.alpha_composite(base, shadow_masked)
    out = Image.alpha_composite(out, glyph)
    return out.resize((OUT, OUT), Image.Resampling.LANCZOS)


def thick_line(d: ImageDraw.ImageDraw, p0: tuple[float, float], p1: tuple[float, float], w: int, col=WHITE):
    d.line([p0, p1], fill=col, width=w)
    r = w / 2.0
    for x, y in (p0, p1):
        d.ellipse([x - r, y - r, x + r, y + r], fill=col)


# ── 16 Individual Crisp App Glyphs (on 512x512 canvas) ────────────────────────


def glyph_terminal(d: ImageDraw.ImageDraw):
    # Outer sleek terminal frame + `>_` prompt
    d.rounded_rectangle([104, 136, 408, 376], radius=34, outline=WHITE_SOFT, width=22)
    green = (110, 231, 183, 255)
    thick_line(d, (162, 206), (226, 256), 28, green)
    thick_line(d, (226, 256), (162, 306), 28, green)
    d.rounded_rectangle([254, 286, 356, 314], radius=14, fill=WHITE)


def glyph_filemanager(d: ImageDraw.ImageDraw):
    # Classic clean rounded folder with top tab and subtle front highlight
    d.rounded_rectangle([104, 144, 246, 212], radius=24, fill=WHITE_SOFT)
    d.rounded_rectangle([104, 174, 408, 368], radius=34, fill=WHITE)
    d.rounded_rectangle([126, 218, 386, 244], radius=12, fill=(217, 119, 6, 70))


def glyph_monitor(d: ImageDraw.ImageDraw):
    # Monitor display frame with live ECG pulse waveform
    d.rounded_rectangle([100, 128, 412, 344], radius=34, outline=WHITE, width=24)
    d.rounded_rectangle([208, 354, 304, 382], radius=14, fill=WHITE)
    pts = [
        (132, 244),
        (184, 244),
        (214, 176),
        (254, 302),
        (292, 210),
        (320, 244),
        (380, 244),
    ]
    for a, b in zip(pts, pts[1:]):
        thick_line(d, a, b, 24, WHITE)


def glyph_settings(d: ImageDraw.ImageDraw):
    # Precision 8-tooth rounded gear with crisp center hole
    cx, cy = 256.0, 256.0
    r_outer = 114.0
    for i in range(8):
        ang = i * (math.pi / 4.0)
        tx = cx + math.cos(ang) * (r_outer + 18)
        ty = cy + math.sin(ang) * (r_outer + 18)
        thick_line(d, (cx + math.cos(ang) * 76, cy + math.sin(ang) * 76), (tx, ty), 46, WHITE)
    d.ellipse([cx - r_outer, cy - r_outer, cx + r_outer, cy + r_outer], fill=WHITE)
    # Punch transparent center ring
    r_hole = 50.0
    d.ellipse([cx - r_hole, cy - r_hole, cx + r_hole, cy + r_hole], fill=(0, 0, 0, 0))


def glyph_uikit(d: ImageDraw.ImageDraw):
    # 3 stacked isometric diamond UI layers
    def diamond(cy: int, col):
        pts = [(256, cy - 58), (394, cy), (256, cy + 58), (118, cy)]
        d.polygon(pts, fill=col)

    diamond(322, (255, 255, 255, 130))
    diamond(260, (255, 255, 255, 195))
    diamond(196, WHITE)


def glyph_devices(d: ImageDraw.ImageDraw):
    # CPU / Hardware microchip with 3 pins per side
    for off in (194, 256, 318):
        thick_line(d, (off, 108), (off, 152), 20, WHITE)
        thick_line(d, (off, 360), (off, 404), 20, WHITE)
        thick_line(d, (108, off), (152, off), 20, WHITE)
        thick_line(d, (360, off), (404, off), 20, WHITE)
    d.rounded_rectangle([152, 152, 360, 360], radius=32, outline=WHITE, width=26)
    d.rounded_rectangle([206, 206, 306, 306], radius=18, fill=WHITE)


def glyph_notes(d: ImageDraw.ImageDraw):
    # Document sheet with crisp text lines and diagonal pencil
    d.rounded_rectangle([126, 108, 358, 396], radius=34, outline=WHITE, width=26)
    d.rounded_rectangle([176, 178, 308, 204], radius=12, fill=WHITE)
    d.rounded_rectangle([176, 236, 308, 262], radius=12, fill=WHITE)
    d.rounded_rectangle([176, 294, 254, 320], radius=12, fill=WHITE)
    # Accent pencil nib at bottom-right
    thick_line(d, (296, 350), (376, 270), 34, WHITE)


def glyph_calculator(d: ImageDraw.ImageDraw):
    # Clean calculator bezel + screen bar + 2x2 operator buttons
    d.rounded_rectangle([128, 102, 384, 410], radius=38, outline=WHITE, width=24)
    d.rounded_rectangle([168, 144, 344, 204], radius=18, fill=WHITE)
    # 2x2 buttons
    for bx in (176, 274):
        for by in (238, 318):
            d.rounded_rectangle([bx, by, bx + 62, by + 56], radius=16, fill=WHITE)


def glyph_installer(d: ImageDraw.ImageDraw):
    # Bold downward install arrow into rounded tray
    thick_line(d, (256, 118), (256, 286), 30, WHITE)
    thick_line(d, (186, 224), (256, 294), 30, WHITE)
    thick_line(d, (326, 224), (256, 294), 30, WHITE)
    # Open tray
    thick_line(d, (124, 316), (124, 376), 28, WHITE)
    thick_line(d, (124, 376), (388, 376), 28, WHITE)
    thick_line(d, (388, 376), (388, 316), 28, WHITE)


def glyph_archive(d: ImageDraw.ImageDraw):
    # Isometric archive parcel box with crisp lid & tape band
    d.rounded_rectangle([114, 124, 398, 198], radius=24, fill=WHITE)
    d.rounded_rectangle([130, 214, 382, 388], radius=30, outline=WHITE, width=26)
    # Handle slot / zipper pull
    d.rounded_rectangle([206, 266, 306, 296], radius=15, fill=WHITE)


def glyph_camera(d: ImageDraw.ImageDraw):
    # Sleek modern camera body with top bump, aperture ring & flash dot
    d.rounded_rectangle([196, 130, 316, 184], radius=22, fill=WHITE)
    d.rounded_rectangle([104, 166, 408, 376], radius=38, fill=WHITE)
    # Cutout lens ring
    d.ellipse([180, 196, 332, 348], fill=(0, 0, 0, 0))
    d.ellipse([212, 228, 300, 316], fill=WHITE)
    # Small flash dot cutout
    d.ellipse([348, 196, 374, 222], fill=(0, 0, 0, 0))


def glyph_capture(d: ImageDraw.ImageDraw):
    # Screen capture crop/viewfinder brackets + center shutter circle (distinct from Camera!)
    L = 74
    w = 28
    # Top-left bracket
    thick_line(d, (118, 118 + L), (118, 118), w, WHITE)
    thick_line(d, (118, 118), (118 + L, 118), w, WHITE)
    # Top-right bracket
    thick_line(d, (394 - L, 118), (394, 118), w, WHITE)
    thick_line(d, (394, 118), (394, 118 + L), w, WHITE)
    # Bottom-left bracket
    thick_line(d, (118, 394 - L), (118, 394), w, WHITE)
    thick_line(d, (118, 394), (118 + L, 394), w, WHITE)
    # Bottom-right bracket
    thick_line(d, (394 - L, 394), (394, 394), w, WHITE)
    thick_line(d, (394, 394), (394, 394 - L), w, WHITE)
    # Center shutter lens ring + core dot
    d.ellipse([184, 184, 328, 328], outline=WHITE, width=24)
    d.ellipse([230, 230, 282, 282], fill=WHITE)


def glyph_clock(d: ImageDraw.ImageDraw):
    # Clean clock ring + 10:10 hands + subtle cardinal ticks
    d.ellipse([112, 112, 400, 400], outline=WHITE, width=28)
    thick_line(d, (256, 256), (256, 174), 24, WHITE)
    thick_line(d, (256, 256), (322, 294), 24, WHITE)
    d.ellipse([238, 238, 274, 274], fill=WHITE)


def glyph_media(d: ImageDraw.ImageDraw):
    # Vibrant beamed eighth musical notes
    # Top tilted beam
    d.polygon([(204, 150), (366, 122), (366, 170), (204, 198)], fill=WHITE)
    # Two vertical stems
    thick_line(d, (214, 176), (214, 332), 26, WHITE)
    thick_line(d, (356, 148), (356, 304), 26, WHITE)
    # Two note heads
    d.ellipse([142, 298, 226, 372], fill=WHITE)
    d.ellipse([284, 270, 368, 344], fill=WHITE)


def glyph_photos(d: ImageDraw.ImageDraw):
    # Rounded gallery frame with sun + twin mountain silhouettes
    d.rounded_rectangle([108, 124, 404, 388], radius=36, outline=WHITE, width=26)
    d.ellipse([160, 172, 218, 230], fill=WHITE)
    # Back peak
    d.polygon([(216, 356), (308, 226), (382, 356)], fill=WHITE)
    # Front left peak
    d.polygon([(130, 356), (206, 260), (282, 356)], fill=WHITE_SOFT)


def glyph_video(d: ImageDraw.ImageDraw):
    # Cinema play badge inside rounded widescreen frame with film sprocket accents
    d.rounded_rectangle([104, 132, 408, 380], radius=38, outline=WHITE, width=26)
    # Clean centered play triangle (optically shifted +10px right)
    pts = [(216, 194), (336, 256), (216, 318)]
    d.polygon(pts, fill=WHITE)
    # Round corners softly via thick_line edges
    for a, b in ((pts[0], pts[1]), (pts[1], pts[2]), (pts[2], pts[0])):
        thick_line(d, a, b, 18, WHITE)


def glyph_store(d: ImageDraw.ImageDraw):
    # Modern shopping bag with arched handle & centered diamond badge
    d.arc([186, 102, 326, 224], start=180, end=360, fill=WHITE, width=26)
    d.rounded_rectangle([126, 174, 386, 392], radius=38, fill=WHITE)
    # Recessed translucent diamond accent in bag center
    cx, cy = 256, 286
    d.polygon(
        [(cx, cy - 48), (cx + 46, cy), (cx, cy + 48), (cx - 46, cy)],
        fill=(14, 165, 233, 220),
    )


SPECS = [
    ("tile_terminal", "apps/artan_terminal/assets/icon.png", "#1E293B", "#0F172A", glyph_terminal),
    ("tile_filemanager", "apps/artan_filemanager/assets/icon.png", "#FBBF24", "#D97706", glyph_filemanager),
    ("tile_monitor", "apps/artan_monitor/assets/icon.png", "#10B981", "#047857", glyph_monitor),
    ("tile_settings", "apps/artan_settings/assets/icon.png", "#8B5CF6", "#5B21B6", glyph_settings),
    ("tile_uikit", "apps/artan_guide/assets/icon.png", "#06B6D4", "#2563EB", glyph_uikit),
    ("tile_devices", "apps/artan_devices/assets/icon.png", "#38BDF8", "#0369A1", glyph_devices),
    ("tile_notes", "apps/artan_notepad/assets/icon.png", "#F59E0B", "#B45309", glyph_notes),
    ("tile_calculator", "apps/artan_calculator/assets/icon.png", "#34D399", "#059669", glyph_calculator),
    ("tile_installer", "apps/artan_installer/assets/icon.png", "#3B82F6", "#1D4ED8", glyph_installer),
    ("tile_store", "apps/artan_store/assets/icon.png", "#0EA5E9", "#1D4ED8", glyph_store),
    ("tile_archive", "apps/artan_archive/assets/icon.png", "#FB923C", "#C2410C", glyph_archive),
    ("tile_camera", "apps/artan_camera/assets/icon.png", "#60A5FA", "#1D4ED8", glyph_camera),
    ("tile_capture", "apps/artan_capture/assets/icon.png", "#F43F5E", "#BE123C", glyph_capture),
    ("tile_clock", "apps/artan_clock/assets/icon.png", "#6366F1", "#3730A3", glyph_clock),
    ("tile_media", "apps/artan_media/assets/icon.png", "#EC4899", "#9D174D", glyph_media),
    ("tile_photos", "apps/artan_photos/assets/icon.png", "#2DD4BF", "#0F766E", glyph_photos),
    ("tile_video", "apps/artan_video/assets/icon.png", "#A855F7", "#6B21A8", glyph_video),
]


def main() -> int:
    ICONS_DIR.mkdir(parents=True, exist_ok=True)
    sheet_path = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    rendered: list[tuple[str, Image.Image]] = []

    for tile_name, app_icon_rel, top_hex, bot_hex, glyph_fn in SPECS:
        base = make_squircle_base(top_hex, bot_hex)
        img = compose_glyph(base, glyph_fn)

        tile_out = ICONS_DIR / f"{tile_name}.png"
        img.save(tile_out, format="PNG", optimize=True)

        app_out = ROOT / app_icon_rel
        app_out.parent.mkdir(parents=True, exist_ok=True)
        img.save(app_out, format="PNG", optimize=True)
        rendered.append((tile_name.removeprefix("tile_"), img))
        print(f"[ICONS] Generated {tile_name}.png & {app_icon_rel} ({OUT}x{OUT})")

    if sheet_path is not None:
        sheet_path.parent.mkdir(parents=True, exist_ok=True)
        cols = 4
        rows = (len(rendered) + cols - 1) // cols
        cell_w, cell_h = 180, 176
        sheet = Image.new("RGBA", (cols * cell_w + 32, rows * cell_h + 32), (14, 18, 28, 255))
        sd = ImageDraw.Draw(sheet)
        for idx, (label, img) in enumerate(rendered):
            r, c = divmod(idx, cols)
            x = 16 + c * cell_w + (cell_w - OUT) // 2
            y = 16 + r * cell_h + 8
            sheet.alpha_composite(img, (x, y))
            sd.text((16 + c * cell_w + 26, y + OUT + 10), label, fill=(226, 232, 240, 255))
        sheet.save(sheet_path, format="PNG")
        print(f"[ICONS] Contact sheet saved to {sheet_path}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
