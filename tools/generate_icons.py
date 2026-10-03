"""Generate the WhisperKey icon set with Pillow (no extra dependencies).

Everything is derived from one microphone glyph defined on a 16-unit grid:
a rounded capsule head, a U-shaped holder arc, a short stem and a base line.
The same constants produce the Pillow raster output and the SVG masters in
``assets/icons/source/``, so the vector reference and the PNGs cannot drift.

Outputs (``assets/icons/``):
  * ``tray_<state>_<theme>_<size>.png`` - monochrome tray icons, transparent
    background. ``theme`` is the taskbar they are meant for: ``dark`` taskbars
    get a white glyph, ``light`` taskbars a near-black one.
  * ``app.ico`` (16..256) and ``app.icns`` (incl. retina) - gradient tile with
    a white glyph, using the cyan -> blue colors of ``assets/logo.png``.
  * ``source/mic.svg`` and ``source/app_icon.svg`` - vector references.

Tray states are told apart by SHAPE, color is only secondary:
  idle    outlined mic
  loading outlined mic + spinner-arc badge
  ready   solid mic
  error   outlined mic + "!" warning-triangle badge
"""

from __future__ import annotations

import io
import logging
import math
import struct
from pathlib import Path

from PIL import Image, ImageDraw

log = logging.getLogger(__name__)

OUTPUT_DIR = Path(__file__).parent.parent / "assets" / "icons"
SOURCE_DIR = OUTPUT_DIR / "source"

# ----------------------------------------------------------------------
# Naming scheme (mirrored at runtime by whisperkey.tray.tray_icon_filename)
# ----------------------------------------------------------------------
STATES = ("idle", "loading", "ready", "error")
THEMES = ("dark", "light")
TRAY_SIZES = (16, 20, 24, 32, 48)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 256)
ICNS_SIZES = (16, 32, 64, 128, 256, 512, 1024)


def tray_icon_name(state: str, theme: str, size: int) -> str:
    return f"tray_{state}_{theme}_{size}.png"


# ----------------------------------------------------------------------
# Colors
# ----------------------------------------------------------------------
GLYPH_COLOR = {"dark": (255, 255, 255, 255), "light": (31, 31, 31, 255)}
BADGE_RED = (229, 72, 77, 255)
BADGE_MARK = (255, 255, 255, 255)
# Sampled from assets/logo.png: the keycap goes from cyan (top) to blue
# (bottom). The cyan end is deepened slightly so a white glyph stays legible.
BRAND_TOP = (0, 190, 245, 255)
BRAND_BOTTOM = (8, 92, 236, 255)

# ----------------------------------------------------------------------
# Glyph geometry, 16-unit grid. Everything is a centerline + a stroke width.
# ----------------------------------------------------------------------
GRID = 16.0
STROKE = 1.5            # >= 1.5 px at the 16 px size
CAPSULE_X0, CAPSULE_X1 = 5.75, 10.25    # centerline of the capsule outline
CAPSULE_Y0, CAPSULE_Y1 = 1.75, 8.75
HOLDER_CX, HOLDER_CY, HOLDER_R = 8.0, 7.5, 5.0   # lower half circle
STEM_Y0 = HOLDER_CY + HOLDER_R                   # 12.5
STEM_Y1 = 14.25
BASE_X0, BASE_X1 = 5.25, 10.75                   # base line at STEM_Y1

# Badges (bottom-right corner), same grid.
BADGE_CX, BADGE_CY = 12.6, 12.6
SPINNER_R, SPINNER_STROKE = 2.2, 1.5
SPINNER_GAP = (300.0, 20.0)   # degrees (Pillow convention) left open
HOLDER_END_BADGED = 62.0      # right arm of the holder is shortened to leave room
HALO = 1.0                    # transparent margin cut around a badge
TRIANGLE = ((12.4, 9.7), (9.6, 14.6), (15.2, 14.6))   # centerline vertices
TRIANGLE_STROKE = 1.2         # rounds the corners
BANG_X = 12.4
BANG_Y0, BANG_Y1, BANG_STROKE = 11.5, 12.9, 1.2
BANG_DOT_Y, BANG_DOT_R = 13.95, 0.6

# App icon: the 16-unit glyph sits centered in a tile APP_EXTENT units wide
# (glyph = 64% of the tile). A heavier stroke keeps small sizes legible.
APP_EXTENT = GRID / 0.64
APP_GLYPH_OFFSET = (APP_EXTENT - GRID) / 2
APP_STROKE = 1.9
# At 32 px and below the glyph is drawn larger so the holder gap survives.
APP_SMALL_MAX = 32
APP_EXTENT_SMALL = GRID / 0.78

SS = 8   # supersampling factor


# ----------------------------------------------------------------------
# Raster drawing
# ----------------------------------------------------------------------
class _Canvas:
    """A supersampled RGBA canvas addressed in 16-unit grid coordinates."""

    def __init__(
        self, px: int, offset: float = 0.0, extent: float = GRID, ss: int = SS
    ) -> None:
        self.px = px
        self.k = px * ss / extent          # supersampled pixels per grid unit
        self.offset = offset               # grid units added to every coordinate
        self.img = Image.new("RGBA", (px * ss, px * ss), (0, 0, 0, 0))
        self.d = ImageDraw.Draw(self.img)

    def p(self, v: float) -> float:
        return (v + self.offset) * self.k

    def w(self, v: float) -> int:
        return max(1, round(v * self.k))

    def disc(self, cx: float, cy: float, r: float, fill) -> None:
        self.d.ellipse(
            [self.p(cx - r), self.p(cy - r), self.p(cx + r), self.p(cy + r)], fill=fill
        )

    def line(self, x0: float, y0: float, x1: float, y1: float, sw: float, color) -> None:
        self.d.line([self.p(x0), self.p(y0), self.p(x1), self.p(y1)], fill=color, width=self.w(sw))
        self.disc(x0, y0, sw / 2, color)
        self.disc(x1, y1, sw / 2, color)

    def result(self) -> Image.Image:
        return self.img.resize((self.px, self.px), Image.Resampling.LANCZOS)


def _draw_mic(
    c: _Canvas, color, *, solid: bool, sw: float = STROKE, holder_end: float = 0.0
) -> None:
    """Draw the glyph. *holder_end* shortens the holder's right arm (degrees)."""
    half = sw / 2
    capsule_r = (CAPSULE_X1 - CAPSULE_X0) / 2
    outer = [
        c.p(CAPSULE_X0 - half), c.p(CAPSULE_Y0 - half),
        c.p(CAPSULE_X1 + half), c.p(CAPSULE_Y1 + half),
    ]
    c.d.rounded_rectangle(
        outer,
        radius=(capsule_r + half) * c.k,
        fill=color if solid else None,
        outline=color,
        width=c.w(sw),
    )
    # Holder: lower half of a circle, with round caps on both ends.
    c.d.arc(
        [
            c.p(HOLDER_CX - HOLDER_R - half), c.p(HOLDER_CY - HOLDER_R - half),
            c.p(HOLDER_CX + HOLDER_R + half), c.p(HOLDER_CY + HOLDER_R + half),
        ],
        start=holder_end,
        end=180,
        fill=color,
        width=c.w(sw),
    )
    c.disc(HOLDER_CX - HOLDER_R, HOLDER_CY, half, color)
    end_rad = math.radians(holder_end)
    c.disc(
        HOLDER_CX + HOLDER_R * math.cos(end_rad),
        HOLDER_CY + HOLDER_R * math.sin(end_rad),
        half,
        color,
    )
    c.line(HOLDER_CX, STEM_Y0, HOLDER_CX, STEM_Y1, sw, color)
    c.line(BASE_X0, STEM_Y1, BASE_X1, STEM_Y1, sw, color)


def _rounded_triangle(c: _Canvas, grow: float, fill) -> None:
    """Draw the warning triangle, optionally grown by *grow* grid units."""
    pts = [(c.p(x), c.p(y)) for x, y in TRIANGLE]
    c.d.polygon(pts, fill=fill)
    c.d.line(pts + [pts[0]], fill=fill, width=c.w(TRIANGLE_STROKE + 2 * grow), joint="curve")
    r = (TRIANGLE_STROKE / 2 + grow) * c.k
    for x, y in pts:
        c.d.ellipse([x - r, y - r, x + r, y + r], fill=fill)


def _cut_halo(c: _Canvas, draw_shape) -> None:
    """Make the area covered by *draw_shape* transparent on the canvas."""
    mask = Image.new("L", c.img.size, 0)
    saved = c.d
    c.d = ImageDraw.Draw(mask)
    try:
        draw_shape(255)
    finally:
        c.d = saved
    c.img.paste((0, 0, 0, 0), mask=mask)


def _badge_spinner(c: _Canvas, color) -> None:
    def halo(fill) -> None:
        c.disc(BADGE_CX, BADGE_CY, SPINNER_R + SPINNER_STROKE / 2 + HALO, fill)

    _cut_halo(c, halo)
    half = SPINNER_STROKE / 2
    bbox = [
        c.p(BADGE_CX - SPINNER_R - half), c.p(BADGE_CY - SPINNER_R - half),
        c.p(BADGE_CX + SPINNER_R + half), c.p(BADGE_CY + SPINNER_R + half),
    ]
    start, end = SPINNER_GAP[1], SPINNER_GAP[0]
    c.d.arc(bbox, start=start, end=end, fill=color, width=c.w(SPINNER_STROKE))
    for deg in (start, end):
        x = BADGE_CX + SPINNER_R * math.cos(math.radians(deg))
        y = BADGE_CY + SPINNER_R * math.sin(math.radians(deg))
        c.disc(x, y, half, color)


def _badge_warning(c: _Canvas) -> None:
    _cut_halo(c, lambda fill: _rounded_triangle(c, HALO, fill))
    _rounded_triangle(c, 0.0, BADGE_RED)
    c.line(BANG_X, BANG_Y0, BANG_X, BANG_Y1, BANG_STROKE, BADGE_MARK)
    c.disc(BANG_X, BANG_DOT_Y, BANG_DOT_R, BADGE_MARK)


def render_tray_icon(state: str, theme: str, size: int) -> Image.Image:
    """Monochrome tray icon on a transparent background."""
    if state not in STATES or theme not in THEMES:
        raise ValueError(f"unknown tray icon {state!r}/{theme!r}")
    color = GLYPH_COLOR[theme]
    c = _Canvas(size)
    badged = state in ("loading", "error")
    _draw_mic(c, color, solid=(state == "ready"), holder_end=HOLDER_END_BADGED if badged else 0.0)
    if state == "loading":
        _badge_spinner(c, color)
    elif state == "error":
        _badge_warning(c)
    return c.result()


def render_app_icon(size: int) -> Image.Image:
    """Rounded-square gradient tile with a white solid glyph, transparent corners."""
    ss = SS if size <= 128 else 4 if size <= 256 else 2   # keep 1024 px memory sane
    px = size * ss
    gradient = Image.new("RGBA", (px, px))
    for y in range(px):
        t = y / (px - 1)
        row = tuple(round(a + (b - a) * t) for a, b in zip(BRAND_TOP, BRAND_BOTTOM))
        gradient.paste(row, (0, y, px, y + 1))
    mask = Image.new("L", (px, px), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        [0, 0, px - 1, px - 1], radius=round(px * 0.22), fill=255
    )
    tile = Image.new("RGBA", (px, px), (0, 0, 0, 0))
    tile.paste(gradient, mask=mask)

    extent = APP_EXTENT_SMALL if size <= APP_SMALL_MAX else APP_EXTENT
    c = _Canvas(size, offset=(extent - GRID) / 2, extent=extent, ss=ss)
    _draw_mic(c, (255, 255, 255, 255), solid=True, sw=APP_STROKE)
    tile.alpha_composite(c.img)
    return tile.resize((size, size), Image.Resampling.LANCZOS)


# ----------------------------------------------------------------------
# SVG masters (same constants as the raster drawing)
# ----------------------------------------------------------------------
def _n(v: float) -> str:
    return f"{v:g}"


def _mic_svg_elements(color: str, *, solid: bool, sw: float = STROKE) -> str:
    capsule_r = (CAPSULE_X1 - CAPSULE_X0) / 2
    fill = color if solid else "none"
    holder_l = HOLDER_CX - HOLDER_R
    holder_r = HOLDER_CX + HOLDER_R
    return (
        f'<rect x="{_n(CAPSULE_X0)}" y="{_n(CAPSULE_Y0)}" '
        f'width="{_n(CAPSULE_X1 - CAPSULE_X0)}" height="{_n(CAPSULE_Y1 - CAPSULE_Y0)}" '
        f'rx="{_n(capsule_r)}" fill="{fill}" stroke="{color}" stroke-width="{_n(sw)}"/>'
        f'<path d="M{_n(holder_l)} {_n(HOLDER_CY)} A{_n(HOLDER_R)} {_n(HOLDER_R)} 0 0 0 '
        f'{_n(holder_r)} {_n(HOLDER_CY)} M{_n(HOLDER_CX)} {_n(STEM_Y0)} V{_n(STEM_Y1)} '
        f'M{_n(BASE_X0)} {_n(STEM_Y1)} H{_n(BASE_X1)}" fill="none" stroke="{color}" '
        f'stroke-width="{_n(sw)}" stroke-linecap="round"/>'
    )


def mic_svg() -> str:
    """Outlined glyph master (idle state); recolor through ``currentColor``."""
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" '
        'width="256" height="256" color="#1f1f1f">\n'
        f"  {_mic_svg_elements('currentColor', solid=False)}\n"
        "</svg>\n"
    )


def app_icon_svg() -> str:
    """Gradient tile with the white solid glyph (the app / installer icon)."""
    extent, offset = APP_EXTENT, APP_GLYPH_OFFSET
    top = "#%02x%02x%02x" % BRAND_TOP[:3]
    bottom = "#%02x%02x%02x" % BRAND_BOTTOM[:3]
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {_n(extent)} {_n(extent)}" '
        'width="256" height="256">\n'
        f'  <defs><linearGradient id="brand" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/>'
        "</linearGradient></defs>\n"
        f'  <rect width="{_n(extent)}" height="{_n(extent)}" rx="{_n(extent * 0.22)}" '
        'fill="url(#brand)"/>\n'
        f'  <g transform="translate({_n(offset)} {_n(offset)})">'
        f"{_mic_svg_elements('#ffffff', solid=True, sw=APP_STROKE)}</g>\n"
        "</svg>\n"
    )


# ----------------------------------------------------------------------
# Containers
# ----------------------------------------------------------------------
# (size in pixels, ICNS type code). Retina entries repeat a pixel size.
ICNS_ENTRIES = (
    (16, b"icp4"),
    (32, b"icp5"),
    (64, b"icp6"),
    (128, b"ic07"),
    (256, b"ic08"),
    (512, b"ic09"),
    (1024, b"ic10"),   # 512@2x
    (32, b"ic11"),     # 16@2x
    (64, b"ic12"),     # 32@2x
    (256, b"ic13"),    # 128@2x
    (512, b"ic14"),    # 256@2x
)


def _write_ico(images: dict[int, Image.Image], path: Path) -> None:
    """Write a multi-size .ico.

    Pillow only keeps sizes that are <= the base image, so the base MUST be the
    largest one; the smaller, individually drawn frames come through append_images.
    """
    sizes = sorted(images)
    largest = images[sizes[-1]]
    largest.save(
        path,
        format="ICO",
        sizes=[(s, s) for s in sizes],
        append_images=[images[s] for s in sizes[:-1]],
    )


def _write_icns(images: dict[int, Image.Image], path: Path) -> None:
    """Write an .icns with embedded PNG entries, including the retina ones."""
    entries = []
    total_size = 8  # header size
    for size, type_code in ICNS_ENTRIES:
        img = images.get(size)
        if img is None:
            continue
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        data = buf.getvalue()
        entry_size = 8 + len(data)
        entries.append(struct.pack(">4sI", type_code, entry_size) + data)
        total_size += entry_size

    if not entries:
        return

    header = struct.pack(">4sI", b"icns", total_size)
    path.write_bytes(header + b"".join(entries))


def generate_all(output_dir: Path = OUTPUT_DIR) -> None:
    """Generate every icon asset into *output_dir*."""
    output_dir.mkdir(parents=True, exist_ok=True)
    source_dir = output_dir / "source"
    source_dir.mkdir(exist_ok=True)

    for state in STATES:
        for theme in THEMES:
            for size in TRAY_SIZES:
                render_tray_icon(state, theme, size).save(
                    output_dir / tray_icon_name(state, theme, size)
                )
    log.info("Generated %s tray icons", len(STATES) * len(THEMES) * len(TRAY_SIZES))

    ico_images = {s: render_app_icon(s) for s in ICO_SIZES}
    _write_ico(ico_images, output_dir / "app.ico")
    log.info("Generated app.ico (%s sizes)", len(ICO_SIZES))

    icns_images = {s: render_app_icon(s) for s in ICNS_SIZES}
    _write_icns(icns_images, output_dir / "app.icns")
    log.info("Generated app.icns")

    (source_dir / "mic.svg").write_text(mic_svg(), encoding="utf-8")
    (source_dir / "app_icon.svg").write_text(app_icon_svg(), encoding="utf-8")
    log.info("Generated SVG masters")


def main() -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    generate_all()


if __name__ == "__main__":
    main()
