import assert from "node:assert/strict";
import { test } from "node:test";

import { composite, contrast, hueAndSaturation, luminance, parseColor, type Rgba } from "./color.ts";

const read = (value: string): Rgba => {
  const color = parseColor(value);
  assert.ok(color, `cannot read ${value}`);
  return color;
};

test("reads the token formats and refuses others", () => {
  assert.deepEqual(parseColor("#0E2233"), { r: 14, g: 34, b: 51, a: 1 });
  assert.deepEqual(parseColor("#ffffff"), { r: 255, g: 255, b: 255, a: 1 });
  assert.deepEqual(parseColor("rgba(14,34,51,0.10)"), { r: 14, g: 34, b: 51, a: 0.1 });
  assert.deepEqual(parseColor("rgb(1, 2, 3)"), { r: 1, g: 2, b: 3, a: 1 });
  for (const bad of ["#fff", "#GGGGGG", "red", "rgba(256,0,0,1)", "rgba(0,0,0,2)", "none", ""]) {
    assert.equal(parseColor(bad), undefined, bad);
  }
});

test("matches WCAG's reference values", () => {
  assert.equal(contrast(read("#FFFFFF"), read("#000000")), 21);
  assert.equal(contrast(read("#123456"), read("#123456")), 1);
  // #767676 is the lightest grey that passes 4.5:1 on white; #777777 is the darkest that fails.
  assert.ok(contrast(read("#767676"), read("#FFFFFF")) >= 4.5);
  assert.ok(contrast(read("#777777"), read("#FFFFFF")) < 4.5);
  assert.ok(Math.abs(luminance(read("#808080")) - 0.2159) < 0.0001);
});

test("contrast is symmetric and between 1 and 21", () => {
  // A small deterministic generator, so a failure repeats.
  let seed = 0x2f6b_1d3a;
  const next = (): number => {
    seed = (seed * 1_103_515_245 + 12_345) >>> 0;
    return (seed >>> 16) & 0xff;
  };
  for (let i = 0; i < 2000; i++) {
    const a: Rgba = { r: next(), g: next(), b: next(), a: 1 };
    const b: Rgba = { r: next(), g: next(), b: next(), a: 1 };
    const ab = contrast(a, b);
    assert.equal(ab, contrast(b, a));
    assert.ok(ab >= 1 && ab <= 21);
  }
});

test("composites a translucent colour over its background", () => {
  const white = read("#FFFFFF");
  assert.deepEqual(composite(read("rgba(0,0,0,0)"), white), white);
  assert.deepEqual(composite(read("#000000"), white), read("#000000"));
  const half = composite(read("rgba(0,0,0,0.5)"), white);
  assert.equal(half.a, 1);
  assert.equal(half.r, 127.5);
});

test("finds hue and saturation", () => {
  assert.deepEqual(hueAndSaturation(read("#FF0000")), { hue: 0, saturation: 1 });
  assert.equal(hueAndSaturation(read("#00FF00")).hue, 120);
  assert.equal(hueAndSaturation(read("#0000FF")).hue, 240);
  assert.equal(hueAndSaturation(read("#808080")).saturation, 0);
  const amber = hueAndSaturation(read("#FFBF00"));
  assert.ok(amber.hue > 44 && amber.hue < 46);
});
