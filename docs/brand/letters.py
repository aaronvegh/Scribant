"""The letters the brand is drawn from (decision 0195): Newsreader at weight 600, the serif the
app ships (packages/tokens/fonts, SIL Open Font Licence), as outlines, and the feelers that grow
from the "a". The icon and the wordmark both draw from here, so their "a" is one shape.
"""

import math
import os

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

FONT = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                    "../../packages/tokens/fonts/newsreader/newsreader-latin-wght-normal.woff2")

PLUM, PLUM_LIGHT, PLUM_DEEP = "#2E1437", "#3A1A45", "#241029"
CREAM, CREAM_DEEP, PAPER = "#FFF4DC", "#F6EBD3", "#FFFBF1"
RED, GOLD = "#C93A2B", "#F2A93B"


class Letters:
    def __init__(self, weight=600):
        self.font = instancer.instantiateVariableFont(TTFont(FONT), {"wght": weight})
        self.glyphs, self.cmap = self.font.getGlyphSet(), self.font.getBestCmap()
        self.em = self.font["head"].unitsPerEm

    def draw(self, ch, size, x, baseline):
        """The letter's outline as SVG path data, its box (left, top, right, bottom), and how far
        the next letter starts after it."""
        glyph, scale = self.glyphs[self.cmap[ord(ch)]], size / self.em
        pen = SVGPathPen(self.glyphs, lambda v: f"{v:.2f}".rstrip("0").rstrip("."))
        glyph.draw(TransformPen(pen, (scale, 0, 0, -scale, x, baseline)))
        bounds = BoundsPen(self.glyphs)
        glyph.draw(bounds)
        left, bottom, right, top = (v * scale for v in bounds.bounds)
        return pen.getCommands(), (x + left, baseline - top, x + right, baseline - bottom), glyph.width * scale


def feelers(box, size, thick=1.0):
    """The two feelers on an "a" whose box is `box`, drawn at `size`, as the path data of their
    parts: each a stroke that flares a little where it leaves the letter and thins toward its
    round tip, as the letter's own strokes do. The parts overlap the letter, so each is a path of
    its own: in one path, outlines that run opposite ways would cut holes in each other."""
    left, top, right, _ = box
    middle = (left + right) / 2 - size * 0.022
    out = []
    for side in (1, -1):
        def at(dx, dy):
            return middle + side * size * dx, top - size * dy
        a, b, c, d = at(0.040, -0.034), at(0.052, 0.086), at(0.106, 0.152), at(0.196, 0.157)
        edge = ([], [])
        steps = 28
        for i in range(steps + 1):
            t = i / steps
            u = 1 - t
            x, y = (u**3 * p + 3 * u * u * t * q + 3 * u * t * t * r + t**3 * s for p, q, r, s in zip(a, b, c, d))
            dx, dy = (3 * u * u * (q - p) + 6 * u * t * (r - q) + 3 * t * t * (s - r) for p, q, r, s in zip(a, b, c, d))
            long = math.hypot(dx, dy)
            half = size * thick * (0.0130 + 0.0060 * u + 0.010 * max(0.0, 1 - t / 0.35) ** 2)
            nx, ny = -dy / long * half, dx / long * half
            edge[0].append((x + nx, y + ny))
            edge[1].append((x - nx, y - ny))
        points = edge[0] + edge[1][::-1]
        out.append("M" + " L".join(f"{x:.2f},{y:.2f}" for x, y in points) + " Z")
        r = size * thick * 0.0130
        cx, cy = d
        out.append(f"M{cx - r:.2f},{cy:.2f} a{r:.2f},{r:.2f} 0 1 0 {2 * r:.2f},0 a{r:.2f},{r:.2f} 0 1 0 {-2 * r:.2f},0 Z")
    return out


def paths(outlines, fill):
    return "".join(f'<path d="{d}" fill="{fill}"/>' for d in outlines)
