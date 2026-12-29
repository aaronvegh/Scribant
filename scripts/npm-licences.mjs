#!/usr/bin/env node
// Checks the licence of every npm package in the workspace, shipped or build-time, against the
// allow list in deny.toml, which cargo-deny applies to Rust crates. A licence expression passes
// when its OR branches include an allowed licence and its AND branches are all allowed.
//
//   node scripts/npm-licences.mjs
//
// Asking before adding a dependency with a licence not on the list (CLAUDE.md) applies here as
// it does to crates; an exception for one package goes in EXCEPTIONS, with Aaron's agreement.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

/** Packages allowed a licence not on the list: name → licence, and why. */
const EXCEPTIONS = new Map([
  // Browser support data, read at build time by Babel inside Storybook; never shipped. Agreed by
  // Aaron on 2026-11-13 (decision 0019).
  ["caniuse-lite", "CC-BY-4.0"],
]);

const deny = readFileSync(new URL("../deny.toml", import.meta.url), "utf8");
const section = deny.split(/^\[licenses\]$/m)[1]?.split(/^\[/m)[0] ?? "";
const list = section.match(/^allow = \[([^\]]*)\]/m)?.[1];
if (list === undefined) {
  console.error("deny.toml has no [licenses] allow list");
  process.exit(1);
}
const allowed = new Set([...list.matchAll(/"([^"]+)"/g)].map((match) => match[1]));

/** Whether an SPDX expression (without nested parentheses beyond one level) is allowed. */
function passes(expression) {
  const bare = expression.trim().replace(/^\((.*)\)$/, "$1");
  return bare.split(/\s+OR\s+/).some((branch) =>
    branch
      .replace(/[()]/g, "")
      .split(/\s+AND\s+/)
      .every((licence) => allowed.has(licence.trim())),
  );
}

const output = execFileSync("pnpm", ["licenses", "list", "--json"], { encoding: "utf8", maxBuffer: 64 << 20 });
const byLicence = JSON.parse(output);

const failures = [];
let count = 0;
for (const [licence, packages] of Object.entries(byLicence)) {
  for (const pkg of packages) {
    count += 1;
    if (passes(licence) || EXCEPTIONS.get(pkg.name) === licence) {
      continue;
    }
    failures.push(`${pkg.name}@${pkg.versions.join(", ")}: ${licence}`);
  }
}

if (failures.length > 0) {
  console.error(`${failures.length} npm package(s) with a licence not allowed by deny.toml:`);
  for (const failure of failures) {
    console.error(`  ${failure}`);
  }
  process.exit(1);
}
console.log(`${count} npm packages, every licence allowed`);
