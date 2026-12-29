/**
 * Scribant's mark (decision 0165): the wordmark's accent alone, a dart pointing down and to the
 * left, split down its middle in the sash's indigo and gold. The app bar shows it beside the
 * apps' tabs, and a new iPhone's first screen above its title. Decorative: the window and the
 * screen are named for the app already.
 *
 * Drawn by the arithmetic of `docs/brand/draw_wordmark.py`'s `accent`, so that the mark and
 * the wordmark's accents are one shape.
 */

import type { ReactNode } from "react";

import "./mark.css";

type Point = readonly [number, number];

/** `points` turned by `degrees` about the origin, as SVG's rotate turns them. */
function turned(points: readonly Point[], degrees: number): Point[] {
  const r = (degrees * Math.PI) / 180;
  const [c, s] = [Math.cos(r), Math.sin(r)];
  return points.map(([x, y]) => [x * c - y * s, x * s + y * c]);
}

/** An SVG path through `points`, closed. */
function path(points: readonly Point[]): string {
  const [first, ...rest] = points.map(([x, y]) => x.toFixed(2) + "," + y.toFixed(2));
  return ["M" + (first ?? ""), ...rest.map((p) => "L" + p), "Z"].join(" ");
}

/**
 * The dart `size` long: an arrowhead with a notched back, pointing up, then turned to point down
 * and to the left. Its two halves, the left one first.
 */
export function dart(size: number): readonly [Point[], Point[]] {
  const [l, w, n] = [size, size * 0.6, size * 0.3];
  const tip: Point = [0, -l / 2];
  const left: Point = [-w / 2, l / 2];
  const notch: Point = [0, l / 2 - n];
  const right: Point = [w / 2, l / 2];
  return [turned([tip, left, notch], 225), turned([tip, notch, right], 225)];
}

/** The view box that holds `shapes`, with `pad` round them. */
export function viewBox(shapes: readonly (readonly Point[])[], pad: number): string {
  const all = shapes.flat();
  const xs = all.map(([x]) => x);
  const ys = all.map(([, y]) => y);
  const [x0, y0] = [Math.min(...xs) - pad, Math.min(...ys) - pad];
  return [x0, y0, Math.max(...xs) + pad - x0, Math.max(...ys) + pad - y0].map((v) => v.toFixed(2)).join(" ");
}

const DART = dart(22);
const DART_BOX = viewBox(DART, 0.5);
const DART_PATHS = DART.map(path);

/** The mark, sized by its container's stylesheet. */
export function Mark({ className }: { readonly className?: string }): ReactNode {
  return (
    <svg className={className} viewBox={DART_BOX} aria-hidden="true" focusable="false">
      <path className="cl-mark-first" d={DART_PATHS[0]} />
      <path className="cl-mark-second" d={DART_PATHS[1]} />
    </svg>
  );
}
