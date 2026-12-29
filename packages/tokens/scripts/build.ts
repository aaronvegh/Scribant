/**
 * Builds the tokens (spec 9.7): checks every mode of every built-in theme, with every accent, against the theme rules, failing
 * on any miss, then writes the themes as CSS custom properties to dist/themes.css.
 *
 *     pnpm --filter @scribant/tokens build
 */

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { ACCENTS, builtInFamilies, builtInThemes, checkChrome, checkShared, checkTheme, defaultTheme, everyVariant, shared, stylesheet } from "../src/index.ts";

// Every theme with every accent, since a person may choose any pairing (decision 0046).
const failures = [...everyVariant(builtInThemes).flatMap(checkTheme), ...checkShared(shared), ...checkChrome()];
if (failures.length > 0) {
  for (const failure of failures) {
    console.error(`${failure.theme}: ${failure.message}`);
  }
  console.error(`${failures.length} theme rule(s) missed (spec 9.7); change src/index.ts`);
  process.exit(1);
}

const dist = join(dirname(fileURLToPath(import.meta.url)), "..", "dist");
mkdirSync(dist, { recursive: true });
writeFileSync(join(dist, "themes.css"), stylesheet(builtInThemes, defaultTheme, shared));
console.log(
  `${builtInFamilies.length} themes, light and dark, with ${ACCENTS.length} accents each pass the contrast check; wrote dist/themes.css`,
);
