#!/usr/bin/env node
// Checks that UI code reads every colour, font, radius and spacing value from @scribant/tokens
// (CLAUDE.md, spec 9.7): no colour literal anywhere in a stylesheet or component, and each
// property that sets a font, radius, spacing or colour uses a `--cl-*` token, a calc() or
// color-mix() of tokens, a keyword, a percentage, the device's safe-area inset, or an `em` multiple
// of the token-set text size. Layout values (widths, flex, grid tracks, outline and
// border widths, and a box-shadow's ring and blur widths) are not tokens and are not checked.
//
//   node scripts/ui-tokens-only.mjs

import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const DIRS = ["packages/ui/src", "packages/ui/.storybook", "apps/client/src"];

/** A colour written out in a stylesheet rather than read from a token. */
const COLOUR = /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(|(?<![\w-])(?:white|black|red|green|blue|gray|grey|orange|yellow|purple|pink)(?![\w-])/i;

/** A colour written out as a string in a component: "#0E2233", 'rgb(…)'. */
const COLOUR_STRING = /["'`]\s*(?:#[0-9a-f]{3,8}\s*["'`]|(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\()/i;

/** Properties whose value must come from tokens. */
const GOVERNED =
  /^(?:color|background(?:-color)?|border(?:-(?:top|right|bottom|left|block|inline))?-color|outline-color|fill|stroke|box-shadow|font-family|font-size|font-weight|letter-spacing|border(?:-[a-z]+)*-radius|padding(?:-[a-z]+)*|margin(?:-[a-z]+)*|gap|row-gap|column-gap)$/;

/** Values that need no token. */
const KEYWORD = /^(?:0|none|transparent|inherit|initial|unset|currentcolor|auto|normal)$/i;

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      return entry.name === "__screenshots__" ? [] : files(path);
    }
    return /\.(?:css|tsx?)$/.test(entry.name) ? [path] : [];
  });
}

/** Strips comments, keeping line numbers. */
function code(text) {
  return text.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " ")).replace(/\/\/.*$/gm, "");
}

/** Whether a value is tokens and arithmetic on them, or only keywords and em multiples. */
function fromTokens(value) {
  const terms = value
    .replace(/!important$/, "")
    .replace(/env\(safe-area-inset-(?:top|right|bottom|left)\)/g, "")
    .trim();
  if (/var\(--cl-/.test(terms)) {
    const rest = terms
      .replace(/var\(--cl-[a-z-]+\)/g, "")
      // React Aria's counts, such as a tree item's depth, multiply tokens; they are not lengths.
      .replace(/var\(--tree-item-level\)/g, "")
      // A fade between tokens, along a named side: its colours are still tokens.
      .replace(/\blinear-gradient\(to (?:top|right|bottom|left)\b/g, "")
      .replace(/\b(?:calc|color-mix)\(|in srgb/g, "")
      .replace(/(?<![\w.])-?\d*\.?\d+(?:%|em)?(?![\w.%])/g, "")
      .replace(/(?<![\w-])(?:transparent|auto)(?![\w-])/g, "")
      .replace(/[\s,()*/+-]/g, "");
    return rest === "";
  }
  if (terms === "") {
    return /env\(safe-area-inset-/.test(value);
  }
  return terms.split(/\s+/).every((term) => KEYWORD.test(term) || /^\d*\.?\d+(?:em|%)$/.test(term));
}

const failures = [];
for (const dir of DIRS) {
  for (const path of files(join(ROOT, dir))) {
    const name = relative(ROOT, path);
    const text = code(readFileSync(path, "utf8"));
    const css = path.endsWith(".css");
    text.split("\n").forEach((line, index) => {
      if ((css ? COLOUR : COLOUR_STRING).test(line.replace(/var\(--cl-[a-z-]+\)/g, ""))) {
        failures.push(`${name}:${index + 1}: a colour that is not a token: ${line.trim()}`);
      }
    });
    if (!css) {
      continue;
    }
    // Every declaration, wherever it sits on its line: `property: value;` or before a `}`.
    for (const match of text.matchAll(/(?<=[{;\s])([a-z-]+)\s*:\s*([^;{}]+?)\s*(?=;|\})/g)) {
      const [, property = "", value = ""] = match;
      // A box-shadow's lengths are ring and blur widths, layout like border widths; its colours
      // must still be tokens.
      const checked =
        property === "box-shadow"
          ? value.replace(/(?<![\w.])-?\d*\.?\d+px(?![\w.%])/g, "0").replace(/(?<![\w-])inset(?![\w-])/g, "")
          : value;
      if (GOVERNED.test(property) && !fromTokens(checked)) {
        const line = text.slice(0, match.index).split("\n").length;
        failures.push(`${name}:${line}: ${property} is not read from tokens: ${value}`);
      }
    }
  }
}

if (failures.length > 0) {
  console.error(failures.join("\n"));
  console.error(`${failures.length} value(s) not from @scribant/tokens; add or use a token in packages/tokens`);
  process.exit(1);
}
console.log(`${DIRS.join(", ")}: every colour, font, radius and spacing value is a token`);
