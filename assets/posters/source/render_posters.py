"""Render Stet 2 release graphics from explicit copy and the current SVG mark.

These are editorial graphics, not application screenshots. Pillow is the only
dependency. Run from the repository root on Windows.
"""
from __future__ import annotations

import argparse
import math
from pathlib import Path
import re
import xml.etree.ElementTree as ET

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / "assets/posters"
SCALE = 2
WIDTH, HEIGHT = 1920, 1080
COLORS = {
    "background": "#101215",
    "paper": "#191B1D",
    "ink": "#F0EDE5",
    "secondary": "#C0C3C5",
    "muted": "#959C9F",
    "rule": "#3D4041",
    "accent": "#D7A574",
    "green": "#C8DEBF",
    "red": "#E7A89F",
    "green_back": "#233A2C",
    "red_back": "#3D2625",
}
FONT_DIR = Path("C:/Windows/Fonts")


def font(name: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONT_DIR / name), size * SCALE)


class Poster:
    def __init__(self) -> None:
        self.image = Image.new("RGB", (WIDTH * SCALE, HEIGHT * SCALE), COLORS["background"])
        self.draw = ImageDraw.Draw(self.image)

    def text(self, xy, value, face="segoeui.ttf", size=30, color="ink"):
        if "\n" in value:
            for index, line in enumerate(value.splitlines()):
                self.text((xy[0], xy[1] + index * size * 1.16), line, face, size, color)
            return
        self.draw.text(tuple(round(v * SCALE) for v in xy), value, font=font(face, size), fill=COLORS.get(color, color), anchor="lt", spacing=8 * SCALE)

    def line(self, xy, color="rule", width=1):
        self.draw.line(tuple(round(v * SCALE) for v in xy), fill=COLORS.get(color, color), width=max(1, round(width * SCALE)))

    def rect(self, xy, color):
        self.draw.rectangle(tuple(round(v * SCALE) for v in xy), fill=COLORS.get(color, color))

    def width(self, text, face, size):
        return self.draw.textlength(text, font=font(face, size)) / SCALE

    def wrap(self, text, max_width, face="segoeui.ttf", size=28):
        lines, line = [], ""
        for word in text.split():
            candidate = (line + " " + word).strip()
            if line and self.width(candidate, face, size) > max_width:
                lines.append(line)
                line = word
            else:
                line = candidate
        if line:
            lines.append(line)
        return lines

    def paragraph(self, xy, text, max_width, face="segoeui.ttf", size=28, color="secondary", leading=42):
        for i, line in enumerate(self.wrap(text, max_width, face, size)):
            self.text((xy[0], xy[1] + i * leading), line, face, size, color)

    def mark(self, x=100, y=74, size=47):
        """Rasterize the existing framed-caret geometry without redesigning it."""
        svg = ET.parse(ROOT / "crates/stet-desktop/web/stet-mark.svg").getroot()
        ns = {"svg": "http://www.w3.org/2000/svg"}
        frame = svg.find("svg:rect", ns)
        path = svg.find("svg:g/svg:path", ns)
        group = svg.find("svg:g", ns)
        assert frame is not None and path is not None and group is not None
        k = size / 26
        rect = [float(frame.attrib[n]) for n in ("x", "y", "width", "height")]
        box = [x + rect[0] * k, y + rect[1] * k, x + (rect[0] + rect[2]) * k, y + (rect[1] + rect[3]) * k]
        self.draw.rectangle(tuple(round(v * SCALE) for v in box), outline=frame.attrib["stroke"], width=round(float(frame.attrib["stroke-width"]) * k * SCALE))
        nums = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", path.attrib["d"])]
        transform = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", group.attrib["transform"])]
        tx, ty, scale, ox, oy = transform
        points = [(x + (tx + scale * (px + ox)) * k, y + (ty + scale * (py + oy)) * k) for px, py in zip(nums[::2], nums[1::2])]
        stroke = float(path.attrib["stroke-width"]) * scale * k
        # Butt caps and a bevel joint, matching the source SVG.
        normals = []
        for p, q in zip(points, points[1:]):
            dx, dy = q[0] - p[0], q[1] - p[1]
            length = math.hypot(dx, dy)
            nx, ny = -dy / length * stroke / 2, dx / length * stroke / 2
            normals.append((nx, ny))
            polygon = [(p[0] + nx, p[1] + ny), (q[0] + nx, q[1] + ny), (q[0] - nx, q[1] - ny), (p[0] - nx, p[1] - ny)]
            self.draw.polygon([(round(a * SCALE), round(b * SCALE)) for a, b in polygon], fill=path.attrib["stroke"])
        p = points[1]
        for sign in (-1, 1):
            triangle = [p, (p[0] + sign * normals[0][0], p[1] + sign * normals[0][1]), (p[0] + sign * normals[1][0], p[1] + sign * normals[1][1])]
            self.draw.polygon([(round(a * SCALE), round(b * SCALE)) for a, b in triangle], fill=path.attrib["stroke"])

    def header(self):
        self.mark()
        self.text((168, 79), "STET", "seguisb.ttf", 38)
        self.line((287, 78, 287, 118))
        self.text((311, 85), "2", "segoeui.ttf", 30, "accent")
        self.text((1623, 86), "WINDOWS", "CascadiaMono.ttf", 20, "muted")

    def save(self, filename):
        OUT.mkdir(parents=True, exist_ok=True)
        final = self.image.resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS)
        path = OUT / filename
        final.save(path, optimize=True)
        return path


def strengths():
    p = Poster()
    p.header()
    p.text((100, 238), "Choose how", "segoeuib.ttf", 89)
    p.text((100, 341), "much to change.", "segoeuib.ttf", 89, "accent")
    p.paragraph((104, 497), "Correct a typo, fix the sentence, or give the wording another pass.", 650, size=31, leading=47)
    p.text((104, 737), "Use your own instructions.", "seguisb.ttf", 29, "accent")
    p.paragraph((104, 792), "Edit the built-in wording or add a custom strength or template.", 650, size=28, leading=42)
    p.line((866, 225, 866, 901))
    rows = [
        (242, "Spelling Only", "Fix spelling and obvious typing errors. Keep the rest of the wording in place."),
        (451, "Full Correction", "Fix spelling, grammar and punctuation while preserving the writer's meaning."),
        (660, "Rewrite & Polish", "Improve clarity and flow while keeping the message and the writer's voice."),
    ]
    for y, title, desc in rows:
        p.text((930, y), title, "seguisb.ttf", 39)
        p.paragraph((933, y + 69), desc, 800, size=28, leading=42)
        if y != rows[-1][0]:
            p.line((930, y + 171, 1816, y + 171))
    p.line((100, 932, 1820, 932))
    p.text((101, 967), "TEMPLATES", "CascadiaMono.ttf", 19, "accent")
    p.text((339, 963), "Dictation Cleanup   /   Notes from Prose   /   Edit Existing Notes   /   Professional Tone", "segoeui.ttf", 25, "secondary")
    return p.save("stet-v2-strengths.png")


def comparison(before: str, after: str):
    p = Poster()
    p.header()
    p.text((100, 216), "The same thought.", "segoeuib.ttf", 84)
    p.text((100, 316), "A cleaner sentence.", "segoeuib.ttf", 84, "accent")
    p.text((104, 453), "Review the changes before you replace the selected text.", "segoeui.ttf", 30, "secondary")
    p.line((100, 554, 1820, 554))
    p.text((103, 601), "ORIGINAL", "CascadiaMono.ttf", 20, "muted")
    p.text((1025, 601), "CORRECTED", "CascadiaMono.ttf", 20, "green")
    p.line((957, 600, 957, 912))
    p.paragraph((101, 665), before, 740, "GeorgiaPro-Regular.ttf", 43, "ink", 67)
    p.paragraph((1023, 665), after, 740, "GeorgiaPro-Regular.ttf", 43, "ink", 67)
    p.line((100, 960, 1820, 960))
    p.text((103, 997), "FULL CORRECTION", "CascadiaMono.ttf", 19, "accent")
    p.text((1022, 993), "Local model. Review, copy or replace.", "segoeui.ttf", 24, "secondary")
    return p.save("stet-v2-before-after.png")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--before")
    parser.add_argument("--after")
    args = parser.parse_args()
    print(strengths())
    if bool(args.before) != bool(args.after):
        parser.error("--before and --after must be supplied together")
    if args.before:
        print(comparison(args.before, args.after))
