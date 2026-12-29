"""Draws Scribant's wordmark (decision 0195): "Scribant" in Newsreader, set as outlines, its last
three letters in the accent and feelers on the "a". Aaron chose this drawing (W3) on 2026-12-27.

Writes wordmark.svg (plum and red, for light backgrounds) and wordmark-dark.svg (cream and gold,
for dark ones) beside this file, which need no font, and the same outlines for the native apps, as
apps/mac/Sources/Workspace/Shared/WordmarkOutlines.swift.

    python3 -m venv /tmp/fonttools && /tmp/fonttools/bin/pip install fonttools brotli
    /tmp/fonttools/bin/python docs/brand/draw_wordmark.py
"""

import os
import re

from letters import CREAM, GOLD, PLUM, RED, Letters, feelers, paths

HERE = os.path.dirname(os.path.abspath(__file__))
SIZE = 200          # the em, in the SVG's units
TRACKING = -0.012   # of the em, between letters
NAME, ACCENT_FROM = "Scribant", 5
TOP, HEIGHT = SIZE * 0.2, SIZE * 0.86


def outlines(letters):
    """Each letter's paths, the feelers with the "a", and the width of them all."""
    x, out = 0.0, []
    for i, ch in enumerate(NAME):
        outline, box, width = letters.draw(ch, SIZE, x, SIZE)
        grown = feelers(box, SIZE, thick=1.1) if i == ACCENT_FROM else []
        out.append([outline, *grown])
        x += width + TRACKING * SIZE
    return out, x


def draw(shapes, width, ink, accent):
    pad = SIZE * 0.06
    view = f"{-pad:.0f} {TOP:.0f} {width + 2 * pad:.0f} {HEIGHT:.0f}"
    drawn = "".join(paths(shape, accent if i >= ACCENT_FROM else ink) for i, shape in enumerate(shapes))
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}"><title>{NAME}</title>{drawn}</svg>\n'


def swift(shapes, width):
    """The outlines in lines of `M x y`, `L x y`, `Q x y x y`, `C x y x y x y` and `Z`, which
    `Wordmark` reads."""
    def plain(shape):
        lines, at = [], (0.0, 0.0)
        for path in shape:
            for op, rest in re.findall(r"([A-Za-z])([^A-Za-z]*)", path):
                n = [float(v) for v in re.findall(r"-?\d*\.?\d+", rest)]
                if op == "a":  # a round tip: two half circles, as four curves
                    if len(n) != 7:
                        raise ValueError("an arc of another shape")
                    r, (x, y) = n[0], at
                    if n[5] > 0:
                        c, k = x + r, 0.5523 * r
                        lines.append(f"C {x:.2f} {y - k:.2f} {c - k:.2f} {y - r:.2f} {c:.2f} {y - r:.2f}")
                        lines.append(f"C {c + k:.2f} {y - r:.2f} {c + r:.2f} {y - k:.2f} {c + r:.2f} {y:.2f}")
                        lines.append(f"C {c + r:.2f} {y + k:.2f} {c + k:.2f} {y + r:.2f} {c:.2f} {y + r:.2f}")
                        lines.append(f"C {c - k:.2f} {y + r:.2f} {x:.2f} {y + k:.2f} {x:.2f} {y:.2f}")
                    continue
                if op == "Z":
                    lines.append("Z")
                    continue
                if op in "HV":
                    for v in n:
                        at = (v, at[1]) if op == "H" else (at[0], v)
                        lines.append(f"L {at[0]:.2f} {at[1]:.2f}")
                    continue
                size = {"M": 2, "L": 2, "Q": 4, "C": 6}[op]
                for k in range(0, len(n), size):
                    lines.append(" ".join([op if op != "M" or k == 0 else "L", *(f"{v:.2f}" for v in n[k:k + size])]))
                    at = tuple(n[k + size - 2:k + size])
        return "\n".join("    " + line for line in lines)

    name = "\n".join(plain(shape) for shape in shapes[:ACCENT_FROM])
    ant = "\n".join(plain(shape) for shape in shapes[ACCENT_FROM:])
    return f'''/// The wordmark's outlines. Written by docs/brand/draw_wordmark.py: change that, not this.
nonisolated enum WordmarkOutlines {{
    static let width = {width:.2f}
    static let top = {TOP:.2f}
    static let height = {HEIGHT:.2f}

    static let first = """
{name}
    """

    static let last = """
{ant}
    """
}}
'''


shapes, width = outlines(Letters())
for name, ink, accent in (("wordmark.svg", PLUM, RED), ("wordmark-dark.svg", CREAM, GOLD)):
    with open(os.path.join(HERE, name), "w", encoding="utf-8") as f:
        f.write(draw(shapes, width, ink, accent))
with open(os.path.join(HERE, "../../apps/mac/Sources/Workspace/Shared/WordmarkOutlines.swift"), "w", encoding="utf-8") as f:
    f.write(swift(shapes, width))
