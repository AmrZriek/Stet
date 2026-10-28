"""Render the adapted Stet cover at 1920x1080 and 1280x640.

The composition follows the v1 cover: mark on the left, wordmark and claim on
the right, a badge row, and a compact correction window. Type, palette and
surfaces follow the Stet 2 editorial system: Georgia display, Segoe UI body,
Cascadia Mono eyebrows, #0a0b0d ground, #1a1b1b paper, #e0ad78 accent.

Run from the repository root:
    python assets/adapted/source/cover/render_cover.py
"""
from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[4]
OUT = ROOT / "assets" / "adapted"
FONTS = Path("C:/Windows/Fonts")
S = 2

PAPER = "#0a0b0d"
INK = "#f0f1f3"
SUB = "#c7cbd1"
MUTED = "#a5adb8"
RED = "#ee9b91"
GREEN = "#a8d5a2"
RULE = "#383e46"
QUIET = "#2b3037"
PANEL = "#1a1b1b"
BAR = "#181b20"
FIELD = "#0e1013"
CARD = "#111317"
AMBER = "#e0ad78"
BONE = "#d9d2c4"
DARK = "#16181b"

SERIF = "georgia.ttf"
SANS = "segoeui.ttf"
SANS_SEMI = "seguisb.ttf"
SANS_BOLD = "segoeuib.ttf"
MONO = "CascadiaMono.ttf"


def font(name: str, size: float) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONTS / name), max(1, round(size * S)))


def px(v: float) -> int:
    return round(v * S)


def xy(v):
    return tuple(px(n) for n in v)


def text_width(value: str, face: str, size: float, tracking: float = 0.0) -> float:
    f = font(face, size)
    if not tracking:
        return f.getlength(value) / S
    return (sum(f.getlength(ch) for ch in value) + tracking * S * max(0, len(value) - 1)) / S


def text(d: ImageDraw.ImageDraw, pos, value: str, face: str, size: float,
         fill: str = INK, tracking: float = 0.0):
    if not tracking:
        d.text(xy(pos), value, font=font(face, size), fill=fill)
        return
    x, y = pos
    f = font(face, size)
    for ch in value:
        d.text(xy((x, y)), ch, font=f, fill=fill)
        x += f.getlength(ch) / S + tracking


def line(d, coords, fill=RULE, width=1.0):
    d.line(xy(coords), fill=fill, width=max(1, px(width)))


def rect(d, box, fill=None, outline=None, width=1.0):
    d.rectangle(xy(box), fill=fill, outline=outline, width=max(1, px(width)))


def draw_mark(d: ImageDraw.ImageDraw, x: float, y: float, size: float,
              color: str = INK):
    """The Stet mark from stet-mark.svg: framed caret, butt caps, bevel joint."""
    k = size / 26.0
    # Frame: x .75 y .75 w 24.5 h 24.5, stroke 1.5.
    rect(d, (x + 0.75 * k, y + 0.75 * k, x + 25.25 * k, y + 25.25 * k),
         outline=color, width=1.5 * k)
    # Caret path transformed by the SVG's group transform.
    pts = [(4.6347, 17.1094), (13.0, 6.7156), (21.3653, 17.1094)]
    pts = [(x + px_ * k, y + py_ * k) for px_, py_ in pts]
    stroke = 4.81 * k
    # Two quads plus a bevel wedge at the apex.
    normals = []
    for p, q in zip(pts, pts[1:]):
        dx, dy = q[0] - p[0], q[1] - p[1]
        length = math.hypot(dx, dy)
        normals.append((-dy / length * stroke / 2, dx / length * stroke / 2))
    for (p, q), (nx, ny) in zip(zip(pts, pts[1:]), normals):
        poly = [(p[0] + nx, p[1] + ny), (q[0] + nx, q[1] + ny),
                (q[0] - nx, q[1] - ny), (p[0] - nx, p[1] - ny)]
        d.polygon([(px(a), px(b)) for a, b in poly], fill=color)
    apex = pts[1]
    for sign in (-1, 1):
        tri = [apex,
               (apex[0] + sign * normals[0][0], apex[1] + sign * normals[0][1]),
               (apex[0] + sign * normals[1][0], apex[1] + sign * normals[1][1])]
        d.polygon([(px(a), px(b)) for a, b in tri], fill=color)


def dashed_circle(d, cx, cy, radius, color=QUIET, width=1.0, dash=7.0, gap=9.0,
                  phase=0.0):
    circumference = 2 * math.pi * radius
    step = dash + gap
    n = max(12, int(circumference / step))
    for i in range(n):
        a0 = phase + (i * step / circumference) * 2 * math.pi
        a1 = a0 + (dash / circumference) * 2 * math.pi
        d.arc(xy((cx - radius, cy - radius, cx + radius, cy + radius)),
              math.degrees(a0), math.degrees(a1), fill=color, width=max(1, px(width)))


def header(im, d, L):
    x = L["margin"]
    y = L["header_y"]
    mark = L["header_mark"]
    draw_mark(d, x, y, mark)
    tx = x + mark + L["header_gap"]
    text(d, (tx, y + mark * 0.16), "STET", SANS_SEMI, L["wordmark"], INK, L["wordmark_track"])
    wx = text_width("STET", SANS_SEMI, L["wordmark"], L["wordmark_track"])
    div_x = tx + wx + L["divider_gap"]
    line(d, (div_x, y + 2, div_x, y + mark - 2), RULE, 1.0)
    text(d, (div_x + L["divider_gap"], y + mark * 0.22), "2", SANS, L["version"], MUTED)
    right = "LOCAL WRITING FOR WINDOWS"
    rw = text_width(right, MONO, L["top_meta"], L["top_meta_track"])
    text(d, (L["right"] - rw, y + mark * 0.24), right, MONO, L["top_meta"], SUB,
         L["top_meta_track"])
    line(d, (L["margin"], L["rule_y"], L["right"], L["rule_y"]), RULE, 1.0)


def badges(im, d, L):
    x0, y0 = L["badge_x"], L["badge_y"]
    labels = ["PRIVACY-FIRST", "100% OFFLINE", "FREE & OPEN SOURCE"]
    h = L["badge_h"]
    pad = L["badge_pad"]
    gap = L["badge_gap"]
    size = L["badge_text"]
    track = L["badge_track"]
    widths = [text_width(t, MONO, size, track) + pad * 2 for t in labels]
    x = x0
    for label, w in zip(labels, widths):
        rect(d, (x, y0, x + w, y0 + h), outline=RULE, width=1.0)
        # Small amber square anchors each claim without turning it into a status chip.
        d.rectangle(xy((x + pad * 0.72, y0 + h / 2 - 2.5,
                        x + pad * 0.72 + 5, y0 + h / 2 + 2.5)), fill=AMBER)
        text(d, (x + pad + 10, y0 + (h - size * 1.18) / 2), label, MONO, size,
             SUB if label != "100% OFFLINE" else INK, track)
        x += w + gap
    return x


def correction_window(im, d, L):
    x, y, w, h = L["win_x"], L["win_y"], L["win_w"], L["win_h"]
    bar = L["win_bar"]
    foot = L["win_foot"]
    body_top = y + bar
    body_bottom = y + h - foot
    rect(d, (x, y, x + w, y + h), fill=PANEL, outline=RULE, width=1.0)
    rect(d, (x, y, x + w, y + bar), fill=BAR)
    line(d, (x, y + bar, x + w, y + bar), QUIET, 1.0)
    # Window titlebar: the app's own lockup, not macOS traffic lights.
    ms = L["win_mark"]
    draw_mark(d, x + L["win_pad"], y + (bar - ms) / 2, ms)
    text(d, (x + L["win_pad"] + ms + 10, y + (bar - L["win_title"] * 1.2) / 2),
         "STET", SANS_SEMI, L["win_title"], INK, 1.2)
    stw = text_width("STET", SANS_SEMI, L["win_title"], 1.2)
    text(d, (x + L["win_pad"] + ms + 10 + stw + 12, y + (bar - L["win_title"] * 1.2) / 2),
         "/  Review", SANS, L["win_title"], SUB)
    ready = "Model ready"
    rw = text_width(ready, SANS, L["win_meta"])
    text(d, (x + w - L["win_pad"] - rw, y + (bar - L["win_meta"] * 1.2) / 2),
         ready, SANS, L["win_meta"], SUB)
    sq = L["win_meta"] * 0.55
    d.rectangle(xy((x + w - L["win_pad"] - rw - sq - 8,
                    y + bar / 2 - sq / 2,
                    x + w - L["win_pad"] - rw - 8,
                    y + bar / 2 + sq / 2)), fill=GREEN)

    # Two diff rows, tinted quietly, with a rule-colour spine.
    rows = [
        ("a bettre way to use ai locally!", RED, "#1c1413", "#241816"),
        ("A better way to use AI locally!", GREEN, "#141d16", "#1a271d"),
    ]
    row_h = (body_bottom - body_top) / 2
    for i, (value, color, tint_a, tint_b) in enumerate(rows):
        ry = body_top + i * row_h
        rect(d, (x + 1, ry, x + w - 1, ry + row_h), fill=tint_a)
        rect(d, (x + 1, ry, x + w - 1, ry + row_h * 0.55), fill=tint_b)
        line(d, (x + L["win_pad"], ry + row_h - 1, x + w - L["win_pad"], ry + row_h - 1),
             QUIET, 1.0)
        d.rectangle(xy((x + L["win_pad"], ry + L["win_line_inset"],
                        x + L["win_pad"] + 3, ry + row_h - L["win_line_inset"])),
                    fill=color)
        text(d, (x + L["win_pad"] + 18, ry + (row_h - L["win_text"] * 1.22) / 2),
             value, SANS, L["win_text"], color)

    # Footer: route information, a shortcut hint, and the real primary action.
    fy = y + h - foot
    rect(d, (x, fy, x + w, y + h), fill=FIELD)
    line(d, (x, fy, x + w, fy), QUIET, 1.0)
    text(d, (x + L["win_pad"], fy + (foot - L["win_footer"] * 1.2) / 2),
         "FULL CORRECTION  ·  2 CHANGES", MONO, L["win_footer"], MUTED,
         L["win_footer_track"])
    bw, bh = L["btn_w"], L["btn_h"]
    bx = x + w - L["win_pad"] - bw
    by = fy + (foot - bh) / 2
    rect(d, (bx, by, bx + bw, by + bh), fill=BONE)
    label = "Replace selection"
    lw = text_width(label, SANS_SEMI, L["btn_text"])
    text(d, (bx + (bw - lw) / 2, by + (bh - L["btn_text"] * 1.2) / 2), label,
         SANS_SEMI, L["btn_text"], DARK)
    hint = "F9 REVIEW"
    hw = text_width(hint, MONO, L["win_footer"], L["win_footer_track"])
    text(d, (bx - 18 - hw, fy + (foot - L["win_footer"] * 1.2) / 2), hint, MONO,
         L["win_footer"], MUTED, L["win_footer_track"])


def footer(im, d, L):
    y = L["footer_y"]
    text(d, (L["margin"], y), "STET 2  /  LOCAL WRITING FOR WINDOWS", MONO,
         L["footer_text"], MUTED, L["footer_track"])
    right = "REVIEW BEFORE YOU REPLACE"
    rw = text_width(right, MONO, L["footer_text"], L["footer_track"])
    text(d, (L["right"] - rw, y), right, MONO, L["footer_text"], MUTED,
         L["footer_track"])
    line(d, (L["margin"], y - 18, L["right"], y - 18), QUIET, 1.0)


def layout_1920():
    return {
        "margin": 96, "right": 1824, "header_y": 62, "rule_y": 135,
        "header_mark": 46, "header_gap": 18, "wordmark": 29, "wordmark_track": 2.6,
        "divider_gap": 15, "version": 17, "top_meta": 14, "top_meta_track": 1.7,
        "mark_center": (420, 540), "mark_size": 300, "ring_inner": 254, "ring_outer": 314,
        "headline_x": 868, "headline_y": 196, "headline": 176,
        "eyebrow_x": 876, "eyebrow_y": 410, "eyebrow": 24, "eyebrow_track": 3.4,
        "tagline_x": 876, "tagline_y": 462, "tagline": 34,
        "badge_x": 876, "badge_y": 548, "badge_h": 48, "badge_text": 15,
        "badge_track": 1.7, "badge_pad": 15, "badge_gap": 12,
        "win_x": 876, "win_y": 646, "win_w": 948, "win_h": 352,
        "win_bar": 50, "win_foot": 52, "win_pad": 22, "win_mark": 24,
        "win_title": 15, "win_meta": 13, "win_text": 30, "win_line_inset": 14,
        "win_footer": 12, "win_footer_track": 1.3, "btn_w": 196, "btn_h": 34,
        "btn_text": 15, "footer_y": 1022, "footer_text": 13, "footer_track": 1.6,
        "content_right": 876 + 948,
    }


def layout_1280():
    return {
        "margin": 64, "right": 1216, "header_y": 32, "rule_y": 86,
        "header_mark": 34, "header_gap": 12, "wordmark": 21, "wordmark_track": 1.8,
        "divider_gap": 11, "version": 13, "top_meta": 10.5, "top_meta_track": 1.1,
        "mark_center": (260, 350), "mark_size": 212, "ring_inner": 168, "ring_outer": 200,
        "headline_x": 516, "headline_y": 104, "headline": 112,
        "eyebrow_x": 522, "eyebrow_y": 244, "eyebrow": 16, "eyebrow_track": 2.3,
        "tagline_x": 522, "tagline_y": 286, "tagline": 24,
        "badge_x": 522, "badge_y": 342, "badge_h": 36, "badge_text": 11.5,
        "badge_track": 1.0, "badge_pad": 10, "badge_gap": 8,
        "win_x": 522, "win_y": 398, "win_w": 694, "win_h": 196,
        "win_bar": 32, "win_foot": 40, "win_pad": 14, "win_mark": 16,
        "win_title": 11, "win_meta": 9.5, "win_text": 18, "win_line_inset": 9,
        "win_footer": 9, "win_footer_track": 0.8, "btn_w": 132, "btn_h": 24,
        "btn_text": 10.5, "footer_y": 616, "footer_text": 9.5, "footer_track": 1.0,
        "content_right": 522 + 694,
    }


def build(L, size, name):
    W, H = size
    im = Image.new("RGB", (W * S, H * S), PAPER)
    d = ImageDraw.Draw(im)

    header(im, d, L)

    # Left: the mark, held inside two quiet orbits. The rings are a deliberate
    # nod to the v1 cover, redrawn in the V2 rule colour rather than a glow.
    cx, cy = L["mark_center"]
    dashed_circle(d, cx, cy, L["ring_inner"], QUIET, 1.0, 6, 10)
    dashed_circle(d, cx, cy, L["ring_outer"], QUIET, 1.0, 3, 15, phase=0.4)
    # Eight registration ticks, barely there.
    for i in range(8):
        a = i * math.pi / 4
        r0, r1 = L["ring_outer"] + 6, L["ring_outer"] + 16
        line(d, (cx + r0 * math.cos(a), cy + r0 * math.sin(a),
                 cx + r1 * math.cos(a), cy + r1 * math.sin(a)), RULE, 1.0)
    ms = L["mark_size"]
    draw_mark(d, cx - ms / 2, cy - ms / 2, ms)

    # Right column.
    hx, hy = L["headline_x"], L["headline_y"]
    text(d, (hx, hy), "Stet", SERIF, L["headline"], INK)
    text(d, (L["eyebrow_x"], L["eyebrow_y"]), "OFFLINE AI AUTOCORRECT", MONO,
         L["eyebrow"], AMBER, L["eyebrow_track"])
    text(d, (L["tagline_x"], L["tagline_y"]),
         "Your private, local Grammarly alternative for Windows.", SANS,
         L["tagline"], SUB)
    badge_end = badges(im, d, L)
    assert badge_end <= L["content_right"] + 1, (name, "badges overflow", badge_end)
    correction_window(im, d, L)
    footer(im, d, L)

    # Fit guards: a clipped headline is worse than a smaller one.
    assert hx + text_width("Stet", SERIF, L["headline"]) <= L["right"], (name, "headline")
    assert L["eyebrow_x"] + text_width("OFFLINE AI AUTOCORRECT", MONO, L["eyebrow"],
                                       L["eyebrow_track"]) <= L["right"], (name, "eyebrow")
    assert L["tagline_x"] + text_width(
        "Your private, local Grammarly alternative for Windows.", SANS,
        L["tagline"]) <= L["right"], (name, "tagline")
    assert L["win_x"] + L["win_w"] <= L["right"] + 1, (name, "window")
    assert L["win_y"] + L["win_h"] < L["footer_y"] - 16, (name, "window/footer")
    assert cy + L["ring_outer"] + 18 < L["footer_y"] - 10, (name, "rings")
    assert cx + L["ring_outer"] < L["win_x"] - 24, (name, "rings/window")

    OUT.mkdir(parents=True, exist_ok=True)
    final = im.resize((W, H), Image.Resampling.LANCZOS)
    path = OUT / name
    final.save(path, optimize=True)
    return path


if __name__ == "__main__":
    print(build(layout_1920(), (1920, 1080), "cover-1920x1080.png"))
    print(build(layout_1280(), (1280, 640), "cover-1280x640.png"))
