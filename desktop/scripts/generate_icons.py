"""Generate WhispeRRust app and tray icons from one vector definition.

The logo (a keycap crossed by a waveform, see assets/logo.png) is defined here
as geometry in a 1024x1024 box. The script writes:

- desktop/src-tauri/icons/source/logo.svg      full-detail vector master
- desktop/src-tauri/icons/source/logo-small.svg simplified glyph for <= 32 px
- desktop/src-tauri/icons/source/icon-master.png 1024 px tile used by `pnpm tauri icon`
- desktop/src-tauri/icons/tray/tray_<state>.png tray icons (same tile + status dot)
- desktop/src/assets/logo.svg                   logo for the UI

Sizes up to 48 px use the simplified glyph (7 thicker bars, thicker keycap)
because the full 29-bar waveform turns into blur at taskbar sizes.

Usage: python desktop/scripts/generate_icons.py [--tile dark|light]
"""

from __future__ import annotations

import argparse
import pathlib

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parents[1]
ICONS = ROOT / "src-tauri" / "icons"

CYAN = (0, 229, 255)
BLUE = (30, 111, 255)
DARK_TILE = (13, 17, 28)
LIGHT_TILE = (255, 255, 255)

# Waveform bar heights (fraction of the glyph height) from the logo, left to right.
FULL_BARS = [
    0.0, 0.07, 0.13, 0.20, 0.36, 0.16, 0.08, 0.10, 0.20, 0.11, 0.23, 0.38, 0.25,
    0.45, 0.72, 0.53, 0.26, 0.33, 0.23, 0.11, 0.20, 0.10, 0.08, 0.23, 0.38, 0.26,
    0.13, 0.07, 0.0,
]
SMALL_BARS = [0.10, 0.24, 0.42, 0.62, 0.42, 0.24, 0.10]


def lerp(a, b, t):
    return tuple(int(round(x + (y - x) * t)) for x, y in zip(a, b))


def hexc(c):
    return "#%02X%02X%02X" % c


class Geometry:
    """Logo geometry inside a square box of side `size` with padding `pad`."""

    def __init__(self, size: float, small: bool):
        self.size = size
        self.small = small
        s = size
        # Proportions measured on assets/logo.png: keycap is 56% of the waveform
        # span wide and 61% tall; the side faces are inset 16%, the front bevel 18%.
        span = s * 0.90
        kw, kh = span * 0.56, span * 0.61
        self.kx0, self.kx1 = s / 2 - kw / 2, s / 2 + kw / 2
        self.ky0, self.ky1 = s / 2 - kh / 2, s / 2 + kh / 2
        self.stroke = s * (0.05 if small else 0.022)
        self.radius = s * (0.06 if small else 0.045)
        self.fx0, self.fx1 = self.kx0 + kw * 0.16, self.kx1 - kw * 0.16
        self.fy0 = self.ky0 + kh * 0.16
        self.fy1 = self.ky1 - kh * 0.18
        self.cy = (self.ky0 + self.ky1) / 2 - kh * 0.03
        bars = SMALL_BARS if small else FULL_BARS
        bar_span = s * 0.66 if small else span
        self.bar_w = s * (0.05 if small else 0.017)
        step = bar_span / (len(bars) - 1)
        x0 = s / 2 - bar_span / 2
        factor = 0.50 if small else 0.375
        self.bars = []
        for i, h in enumerate(bars):
            x = x0 + i * step
            length = max(h * s * factor, self.bar_w * 1.6)
            self.bars.append((x, length, abs(x - s / 2) / (bar_span / 2)))

    def keycap_lines(self):
        """Polylines of the keycap: outer outline, face, bevel joints."""
        lines = []
        lines.append(("outline", None))
        # Side faces and the bottom edge of the top face; the top edge is shared
        # with the outline, as in the logo (the key is seen slightly from above).
        lines.append(("face", [(self.fx0, self.fy0), (self.fx0, self.fy1),
                               (self.fx1, self.fy1), (self.fx1, self.fy0)]))
        lines.append(("bevel", [(self.kx0 + self.radius * 0.6, self.ky0 + self.radius * 0.6),
                                (self.fx0, self.fy0)]))
        lines.append(("bevel", [(self.kx1 - self.radius * 0.6, self.ky0 + self.radius * 0.6),
                                (self.fx1, self.fy0)]))
        lines.append(("bevel", [(self.kx0 + self.radius * 0.6, self.ky1 - self.radius * 0.6),
                                (self.fx0, self.fy1)]))
        lines.append(("bevel", [(self.kx1 - self.radius * 0.6, self.ky1 - self.radius * 0.6),
                                (self.fx1, self.fy1)]))
        return lines


def keycap_color(g: Geometry, y: float):
    t = (y - g.ky0) / (g.ky1 - g.ky0)
    return lerp(CYAN, BLUE, max(0.0, min(1.0, t)))


def bar_color(dist: float):
    return lerp(CYAN, BLUE, max(0.0, min(1.0, dist * 1.1)))


def render_glyph(size: int, small: bool, ss: int = 8) -> Image.Image:
    """Rasterize the glyph with supersampling, transparent background."""
    big = size * ss
    g = Geometry(big, small)
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    w = max(1, int(round(g.stroke)))

    # Keycap drawn in a mask, coloured by a vertical gradient.
    mask = Image.new("L", (big, big), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([g.kx0, g.ky0, g.kx1, g.ky1], radius=g.radius, outline=255, width=w)
    for kind, pts in g.keycap_lines():
        if pts:
            md.line(pts, fill=255, width=w if kind == "face" else max(1, int(w * 0.8)), joint="curve")
    # Gaps where the waveform crosses the keycap sides (as in the logo).
    if True:
        gap = big * (0.06 if small else 0.035)
        for x in (g.kx0, g.kx1, g.fx0, g.fx1):
            md.rectangle([x - w, g.cy - gap, x + w, g.cy + gap], fill=0)
    grad = Image.new("RGBA", (big, big))
    gd = ImageDraw.Draw(grad)
    for y in range(big):
        gd.line([(0, y), (big, y)], fill=keycap_color(g, y) + (255,))
    img.paste(grad, (0, 0), mask)

    d = ImageDraw.Draw(img)
    for x, length, dist in g.bars:
        c = bar_color(dist) + (255,)
        half = length / 2
        d.rounded_rectangle([x - g.bar_w / 2, g.cy - half, x + g.bar_w / 2, g.cy + half],
                            radius=g.bar_w / 2, fill=c)
    return img.resize((size, size), Image.LANCZOS)


def svg(size: int, small: bool) -> str:
    g = Geometry(size, small)
    w = g.stroke
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" fill="none">',
        "<defs>",
        f'<linearGradient id="k" x1="0" y1="{g.ky0:.1f}" x2="0" y2="{g.ky1:.1f}" gradientUnits="userSpaceOnUse">'
        f'<stop offset="0" stop-color="{hexc(CYAN)}"/><stop offset="1" stop-color="{hexc(BLUE)}"/></linearGradient>',
    ]
    gap = size * (0.06 if small else 0.035)
    parts.append(f'<mask id="m"><rect width="{size}" height="{size}" fill="white"/>')
    for x in (g.kx0, g.kx1, g.fx0, g.fx1):
        parts.append(f'<rect x="{x - w:.1f}" y="{g.cy - gap:.1f}" width="{2 * w:.1f}" height="{2 * gap:.1f}" fill="black"/>')
    parts.append("</mask>")
    parts += [
        "</defs>",
        f'<g mask="url(#m)" stroke="url(#k)" stroke-width="{w:.1f}" stroke-linecap="round" stroke-linejoin="round">',
        f'<rect x="{g.kx0:.1f}" y="{g.ky0:.1f}" width="{g.kx1 - g.kx0:.1f}" height="{g.ky1 - g.ky0:.1f}" rx="{g.radius:.1f}"/>',
    ]
    for kind, pts in g.keycap_lines():
        if pts:
            pts_s = " ".join(f"{x:.1f},{y:.1f}" for x, y in pts)
            parts.append(f'<polyline points="{pts_s}"/>')
    parts.append("</g>")
    for x, length, dist in g.bars:
        parts.append(
            f'<rect x="{x - g.bar_w / 2:.1f}" y="{g.cy - length / 2:.1f}" width="{g.bar_w:.1f}" '
            f'height="{length:.1f}" rx="{g.bar_w / 2:.1f}" fill="{hexc(bar_color(dist))}"/>'
        )
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def tile(size: int, glyph_small: bool, tile_rgb, scale: float = 1.08) -> Image.Image:
    """Rounded tile with the glyph scaled up so it fills the tile."""
    ss = 4
    big = size * ss
    base = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    ImageDraw.Draw(base).rounded_rectangle([0, 0, big - 1, big - 1], radius=int(big * 0.225),
                                           fill=tile_rgb + (255,))
    base = base.resize((size, size), Image.LANCZOS)
    gsize = int(size * scale)
    glyph = render_glyph(gsize, glyph_small)
    off = (size - gsize) // 2
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    layer.paste(glyph, (off, off), glyph)
    base.alpha_composite(layer)
    return base


STATE_DOTS = {
    "idle": (148, 163, 184),
    "loading": (251, 191, 36),
    "ready": (34, 197, 94),
    "error": (248, 113, 113),
}


def tray_icon(state: str, tile_rgb, size: int = 64) -> Image.Image:
    img = tile(size, True, tile_rgb)
    ss = 4
    big = Image.new("RGBA", (size * ss, size * ss), (0, 0, 0, 0))
    d = ImageDraw.Draw(big)
    r = size * ss * 0.2
    cx = cy = size * ss - r - 1
    d.ellipse([cx - r - ss * 3, cy - r - ss * 3, cx + r + ss * 3, cy + r + ss * 3], fill=tile_rgb + (255,))
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=STATE_DOTS[state] + (255,))
    img.alpha_composite(big.resize((size, size), Image.LANCZOS))
    return img


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--tile", choices=["dark", "light"], default="dark")
    ap.add_argument("--out", type=pathlib.Path, default=ICONS)
    args = ap.parse_args()
    tile_rgb = DARK_TILE if args.tile == "dark" else LIGHT_TILE

    src = args.out / "source"
    src.mkdir(parents=True, exist_ok=True)
    (src / "logo.svg").write_text(svg(1024, False), encoding="utf-8")
    (src / "logo-small.svg").write_text(svg(1024, True), encoding="utf-8")
    tile(1024, False, tile_rgb).save(src / "icon-master.png")

    # Hand-built ICO: small sizes use the simplified glyph.
    frames = {s: tile(s, s <= 48, tile_rgb) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)}
    frames[256].save(args.out / "icon.ico", sizes=[(s, s) for s in frames],
                     append_images=[frames[s] for s in frames if s != 256])
    frames[32].save(args.out / "32x32.png")
    frames[128].save(args.out / "128x128.png")
    tile(256, False, tile_rgb).save(args.out / "128x128@2x.png")

    tray = args.out / "tray"
    tray.mkdir(exist_ok=True)
    for state in STATE_DOTS:
        tray_icon(state, tile_rgb).save(tray / f"tray_{state}.png")

    ui = ROOT / "src" / "assets"
    ui.mkdir(parents=True, exist_ok=True)
    (ui / "logo.svg").write_text(svg(1024, False), encoding="utf-8")


if __name__ == "__main__":
    main()
