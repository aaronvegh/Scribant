#!/usr/bin/env node
// Checks that every string the person reads comes from Fluent (spec 9.4, decision 0045).
//
// For each package with strings (the component library and the app):
//
// - Each `.ftl` parses, with no junk.
// - Each id used in code, as `t("…")`, `msg("…")` or `<Localized id="…">`, is in the package's
//   English `.ftl`, given the arguments its message uses and no others.
// - Each English message is used somewhere: in the package's code, or named in the Rust that
//   words text from its messages.
// - Another language has no id or argument that English lacks.
// - No ids are given twice across packages, since the app merges them.
// - No words are written in the code instead: text in JSX, a text attribute such as
//   `aria-label` or `placeholder` given a literal, or a string literal that reads as prose
//   (starting with a capital or ending in . … ? ! :, with more than one word). A line, or the
//   line before it, that says `strings:` and why, is let off: the product's name, say.
//
// Stories, tests and fixtures hold sample data, not the product's strings, and are not checked.
//
//   node scripts/strings.mjs              check this repository
//   node scripts/strings.mjs --self-test  check that the rules catch what they should

import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

import { parse } from "@fluent/syntax";
import ts from "typescript";

const ROOT = new URL("..", import.meta.url).pathname;
const SOURCE = "en";

const PACKAGES = [
  { name: "@scribant/ui", src: "packages/ui/src", locales: "packages/ui/locales" },
  // The phone's push extension words its alerts in Rust from the app's messages (decision 0144).
  { name: "@scribant/client", src: "apps/client/src", locales: "apps/client/locales", rust: ["crates/scribant-push-extension/src"] },
];

/** Attributes whose value the person reads or hears. */
const TEXT_ATTRIBUTES = new Set([
  "aria-label",
  "aria-description",
  "aria-roledescription",
  "aria-valuetext",
  "aria-placeholder",
  "title",
  "placeholder",
  "alt",
  "label",
  "description",
  "emptyMessage",
  "closeLabel",
  "dismissLabel",
  "errorMessage",
]);

const LETTER = /\p{L}/u;

/** Reads as prose: two or more words, starting with a capital or ending as a sentence does. */
function prose(text) {
  const trimmed = text.trim();
  if (!/\p{L}+[\s ]+\S*\p{L}/u.test(trimmed)) {
    return false;
  }
  return /^\p{Lu}/u.test(trimmed) || /[.…?!:]$/u.test(trimmed);
}

function walkFiles(dir, keep) {
  const found = [];
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      if (name !== "node_modules" && name !== "__screenshots__") found.push(...walkFiles(path, keep));
    } else if (keep(path)) {
      found.push(path);
    }
  }
  return found;
}

const isCode = (path) =>
  /\.(ts|tsx)$/.test(path) && !/\.(test|stories)\.tsx?$/.test(path) && !/(^|\/)fixtures\.tsx?$/.test(path) && !path.endsWith(".d.ts");

/** The variables a pattern, or anything inside it, refers to. */
function variables(node, into = new Set()) {
  if (Array.isArray(node)) {
    for (const item of node) variables(item, into);
  } else if (node !== null && typeof node === "object") {
    if (node.type === "VariableReference") into.add(node.id.name);
    for (const [key, value] of Object.entries(node)) {
      if (key !== "span") variables(value, into);
    }
  }
  return into;
}

/** Each locale's messages, as id → variables, with any problems. */
function readLocales(root, dir, problems) {
  const locales = new Map();
  for (const locale of readdirSync(dir)) {
    const messages = new Map();
    for (const file of walkFiles(join(dir, locale), (p) => p.endsWith(".ftl"))) {
      const where = relative(root, file);
      for (const entry of parse(readFileSync(file, "utf8"), { withSpans: false }).body) {
        if (entry.type === "Junk") {
          problems.push(`${where}: does not parse: ${entry.content.trim().split("\n")[0]}`);
        } else if (entry.type === "Message" || entry.type === "Term") {
          const id = (entry.type === "Term" ? "-" : "") + entry.id.name;
          if (messages.has(id)) problems.push(`${where}: ${id} is given twice`);
          messages.set(id, { vars: variables([entry.value, entry.attributes]), where });
        }
      }
    }
    locales.set(locale, messages);
  }
  return locales;
}

function hasStringsNote(source, node) {
  const { line } = source.getLineAndCharacterOfPosition(node.getStart(source));
  const lines = source.text.split("\n");
  return [lines[line], lines[line - 1]].some((l) => l !== undefined && /strings:/.test(l));
}

function literalText(node) {
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return node.text;
  if (ts.isTemplateExpression(node)) {
    return [node.head.text, ...node.templateSpans.map((s) => s.literal.text)].join(" ").replace(/\s+/g, " ").trim();
  }
  return null;
}

/** The ids a call's first argument names: a literal, or either branch of a condition. */
function idsOf(node) {
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return [node.text];
  if (ts.isConditionalExpression(node)) {
    const both = [idsOf(node.whenTrue), idsOf(node.whenFalse)];
    return both.every((b) => b !== null) ? both.flat() : null;
  }
  if (ts.isParenthesizedExpression(node)) return idsOf(node.expression);
  return null;
}

/** The argument names an object literal gives, or null if they cannot be known. */
function argNames(node) {
  if (node === undefined) return new Set();
  if (!ts.isObjectLiteralExpression(node)) return null;
  const names = new Set();
  for (const property of node.properties) {
    if ((ts.isPropertyAssignment(property) || ts.isShorthandPropertyAssignment(property)) && ts.isIdentifier(property.name)) {
      names.add(property.name.text);
    } else {
      return null;
    }
  }
  return names;
}

function attribute(element, name) {
  return element.attributes.properties.find((a) => ts.isJsxAttribute(a) && a.name.getText() === name);
}

/** The findings for one package of code and its locales. */
function checkPackage(pkg, root, seenIds, problems) {
  const locales = readLocales(root, join(root, pkg.locales), problems);
  const source = locales.get(SOURCE) ?? new Map();
  for (const [locale, messages] of locales) {
    if (locale === SOURCE) continue;
    for (const [id, { vars, where }] of messages) {
      const original = source.get(id);
      if (original === undefined) {
        problems.push(`${where}: ${id} is not in ${SOURCE}`);
      } else {
        for (const v of vars) if (!original.vars.has(v)) problems.push(`${where}: ${id} uses $${v}, which ${SOURCE} does not`);
      }
    }
  }
  for (const id of source.keys()) {
    if (seenIds.has(id)) problems.push(`${pkg.name}: ${id} is also in ${seenIds.get(id)}`);
    seenIds.set(id, pkg.name);
  }

  const used = new Set();
  const use = (file, node, ids, args) => {
    for (const id of ids) {
      const message = source.get(id);
      const at = `${file}:${node.getSourceFile().getLineAndCharacterOfPosition(node.getStart()).line + 1}`;
      if (message === undefined) {
        problems.push(`${at}: no message ${id} in ${pkg.locales}/${SOURCE}`);
        continue;
      }
      used.add(id);
      if (args === null) continue;
      for (const v of message.vars) if (!args.has(v)) problems.push(`${at}: ${id} needs $${v}`);
      for (const a of args) if (!message.vars.has(a)) problems.push(`${at}: ${id} does not use ${a}`);
    }
  };

  for (const path of walkFiles(join(root, pkg.src), isCode)) {
    const file = relative(root, path);
    const sourceFile = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true, path.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
    const report = (node, what) => {
      if (!hasStringsNote(sourceFile, node)) {
        problems.push(`${file}:${sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile)).line + 1}: ${what}`);
      }
    };
    const visit = (node, exempt) => {
      if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node) || ts.isLiteralTypeNode(node)) return;
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && (node.expression.text === "t" || node.expression.text === "msg")) {
        const [first, second] = node.arguments;
        const ids = first === undefined ? null : idsOf(first);
        if (ids !== null) {
          use(file, node, ids, argNames(second));
          if (second !== undefined) visit(second, exempt);
          return;
        }
      }
      // An error thrown, or written to the console, is for developers.
      if ((ts.isNewExpression(node) && /Error$/.test(node.expression.getText(sourceFile))) || (ts.isCallExpression(node) && /^console\./.test(node.expression.getText(sourceFile)))) {
        return;
      }
      if ((ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) && node.tagName.getText(sourceFile) === "Localized") {
        const id = attribute(node, "id");
        const vars = attribute(node, "vars");
        if (id?.initializer && ts.isStringLiteral(id.initializer)) {
          const given = vars?.initializer && ts.isJsxExpression(vars.initializer) ? argNames(vars.initializer.expression) : new Set();
          use(file, node, [id.initializer.text], given);
        }
      }
      if (ts.isJsxText(node) && LETTER.test(node.text)) {
        report(node, `words in JSX: ${JSON.stringify(node.text.trim())}`);
      }
      if (ts.isJsxAttribute(node) && TEXT_ATTRIBUTES.has(node.name.getText(sourceFile)) && node.initializer) {
        const value = ts.isJsxExpression(node.initializer) ? node.initializer.expression : node.initializer;
        const text = value === undefined ? null : literalText(value);
        if (text !== null && LETTER.test(text)) {
          report(node, `words in ${node.name.getText(sourceFile)}: ${JSON.stringify(text)}`);
          return;
        }
      }
      if (ts.isJsxExpression(node) && node.expression !== undefined && ts.isJsxElement(node.parent)) {
        const text = literalText(node.expression);
        if (text !== null && LETTER.test(text)) {
          report(node, `words in JSX: ${JSON.stringify(text)}`);
          return;
        }
      }
      if ((ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateExpression(node))) {
        const text = literalText(node);
        const isKey = ts.isPropertyAssignment(node.parent) && node.parent.name === node;
        if (text !== null && !isKey && prose(text)) report(node, `prose in a string: ${JSON.stringify(text)}`);
      }
      ts.forEachChild(node, (child) => visit(child, exempt));
    };
    visit(sourceFile, false);
  }

  // Rust that words text from these messages names each id as a string literal; its own tests
  // check the messages and their arguments, by the words they make.
  for (const dir of pkg.rust ?? []) {
    for (const path of walkFiles(join(root, dir), (p) => p.endsWith(".rs"))) {
      for (const [, id] of readFileSync(path, "utf8").matchAll(/"([a-z][a-z0-9-]*)"/g)) {
        if (source.has(id)) used.add(id);
      }
    }
  }

  for (const [id, { where }] of source) {
    if (!id.startsWith("-") && !used.has(id)) problems.push(`${where}: ${id} is not used`);
  }
}

/** Every finding, as messages; empty if every rule holds. */
export function check(packages, root = ROOT) {
  const problems = [];
  const seenIds = new Map();
  for (const pkg of packages) checkPackage(pkg, root, seenIds, problems);
  return problems;
}

function selfTest() {
  const root = join(ROOT, "scripts/fixtures/strings");
  const got = check([{ name: "fixture", src: "src", locales: "locales" }], root);
  const want = [
    "locales/en/fixture.ftl: does not parse",
    "locales/en/fixture.ftl: unused-message is not used",
    "locales/fr/fixture.ftl: only-french is not in en",
    "locales/fr/fixture.ftl: greeting uses $extra, which en does not",
    "src/bad.tsx:7: no message missing-message",
    "src/bad.tsx:8: greeting needs $name",
    "src/bad.tsx:9: greeting does not use surplus",
    'src/bad.tsx:12: words in JSX: "Hello there"',
    'src/bad.tsx:13: words in aria-label: "Close"',
    'src/bad.tsx:14: words in placeholder: "Type here"',
    'src/bad.tsx:15: words in JSX: "Written in"',
    'src/bad.tsx:19: prose in a string: "Up to date"',
    'src/bad.tsx:20: prose in a string: "Something went wrong."',
  ];
  const missing = want.filter((w) => !got.some((g) => g.startsWith(w)));
  const extra = got.filter((g) => !want.some((w) => g.startsWith(w)));
  if (missing.length > 0 || extra.length > 0) {
    console.error("strings self-test failed.\nnot caught:\n  " + missing.join("\n  ") + "\nunexpected:\n  " + extra.join("\n  "));
    process.exit(1);
  }
  console.log(`strings self-test: the rules caught all ${want.length} problems, and nothing else.`);
}

if (process.argv.includes("--self-test")) {
  selfTest();
} else {
  const problems = check(PACKAGES);
  if (problems.length > 0) {
    console.error(problems.join("\n"));
    console.error(`\n${problems.length} problem(s) with strings (decision 0045).`);
    process.exit(1);
  }
  console.log(`${PACKAGES.map((p) => p.name).join(", ")}: every string comes from Fluent, and every message is used`);
}
