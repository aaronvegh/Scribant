"""Draws the app's icon (decision 0195): the wordmark's "a" with its feelers, in cream on plum.
Aaron chose this drawing on 2026-12-27.

Writes, into apps/client/src-tauri/icons/source, where scripts/make-icons.sh renders every size:
- icon.svg, the Mac's icon: on Apple's icon grid, an 824-point rounded square on a 1024 canvas;
- icon-small.svg, the same at 32 pixels and below, larger in its square and with thicker feelers;
- icon-ios.svg, the iPhone's and iPad's: the full 1024 square, which iOS rounds itself.
And beside this file, mark.svg and mark-dark.svg, the "a" alone, for light and dark grounds.

    python3 -m venv /tmp/fonttools && /tmp/fonttools/bin/pip install fonttools brotli
    /tmp/fonttools/bin/python docs/brand/draw_icon.py
"""

import os

from letters import CREAM, PLUM, PLUM_DEEP, PLUM_LIGHT, Letters, feelers, paths

HERE = os.path.dirname(os.path.abspath(__file__))
ICONS = os.path.join(HERE, "../../apps/client/src-tauri/icons/source")
letters = Letters()


def mark(size, fill, thick=1.0):
    """The "a" and its feelers, balanced on (512, 512) by eye: a little left of its box's middle,
    since the letter's tail reaches out to the right, and a little high, as its weight is low."""
    _, (left, top, right, bottom), _ = letters.draw("a", size, 0, 0)
    x = 512 - (left + right) / 2 - size * -0.006
    baseline = 512 + (bottom - top + size * 0.178) / 2 - size * 0.012
    outline, box, _ = letters.draw("a", size, x, baseline)
    return paths([outline, *feelers(box, size, thick)], fill)


GROUND = (f'<linearGradient id="plum" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{PLUM_LIGHT}"/>'
          f'<stop offset="1" stop-color="{PLUM_DEEP}"/></linearGradient>')


def mac(size, thick):
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<defs>
  {GROUND}
  <filter id="drop" x="-10%" y="-10%" width="120%" height="125%"><feDropShadow dx="0" dy="12" stdDeviation="14" flood-color="#000" flood-opacity="0.28"/></filter>
</defs>
<rect x="100" y="100" width="824" height="824" rx="185" fill="url(#plum)" filter="url(#drop)"/>
{mark(size, CREAM, thick)}
</svg>
'''


def ios():
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<defs>{GROUND}</defs>
<rect width="1024" height="1024" fill="url(#plum)"/>
{mark(1010, CREAM)}
</svg>
'''


def alone(fill):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="212 192 600 640"><title>Scribant</title>'
            f'{mark(960, fill)}</svg>\n')


for folder, name, svg in ((ICONS, "icon.svg", mac(830, 1.0)), (ICONS, "icon-small.svg", mac(950, 1.5)),
                          (ICONS, "icon-ios.svg", ios()), (HERE, "mark.svg", alone(PLUM)), (HERE, "mark-dark.svg", alone(CREAM))):
    with open(os.path.join(folder, name), "w", encoding="utf-8") as f:
        f.write(svg)
