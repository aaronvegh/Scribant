#!/usr/bin/env node
// Checks that every app crate reaches the platform through the SDK alone (spec 7.8, decision
// 0029). An app crate is one whose Cargo.toml has `[package.metadata.scribant] app = true`.
//
// - Among the workspace's crates, an app may depend directly on `scribant-sdk` and nothing
//   else, in any kind of dependency (normal, build or dev).
// - Nothing it depends on, however indirectly, may be a workspace crate outside the SDK's own
//   dependencies, or a database driver.
//
//   node scripts/app-deps.mjs                 check this workspace
//   node scripts/app-deps.mjs --self-test     check that the rule catches a forbidden dependency

import { execFileSync } from "node:child_process";
import { join } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const SDK = "scribant-sdk";
/** Crates that reach a database, which an app never does but through the SDK. */
const DRIVERS = new Set(["sqlx", "sqlx-core", "sqlx-postgres", "postgres", "tokio-postgres", "rusqlite", "diesel"]);

function metadata(manifestPath) {
  const out = execFileSync(
    "cargo",
    ["metadata", "--format-version", "1", "--locked", "--manifest-path", manifestPath],
    { encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
  );
  return JSON.parse(out);
}

/** The rule's findings for one workspace, as messages; empty if it holds. */
export function violations(meta) {
  const packages = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const members = new Set(meta.workspace_members);
  const name = (id) => packages.get(id).name;

  const closure = (start) => {
    const seen = new Set();
    const stack = [...start];
    while (stack.length > 0) {
      const id = stack.pop();
      if (seen.has(id)) continue;
      seen.add(id);
      for (const dep of nodes.get(id)?.deps ?? []) stack.push(dep.pkg);
    }
    return seen;
  };

  const sdk = [...members].find((id) => name(id) === SDK);
  // The SDK and what it needs are what an app may reach of the workspace.
  const allowed = sdk ? closure([sdk]) : new Set();

  const found = [];
  for (const id of members) {
    const pkg = packages.get(id);
    if (pkg.metadata?.scribant?.app !== true) continue;
    const direct = nodes.get(id)?.deps ?? [];
    for (const dep of direct) {
      if (members.has(dep.pkg) && name(dep.pkg) !== SDK) {
        found.push(`${pkg.name}: depends on ${name(dep.pkg)}; an app may depend on ${SDK} alone among Scribant's crates`);
      }
    }
    const reached = closure(direct.map((d) => d.pkg));
    for (const r of reached) {
      if (members.has(r) && !allowed.has(r) && !direct.some((d) => d.pkg === r)) {
        found.push(`${pkg.name}: reaches ${name(r)} through its dependencies`);
      }
      if (DRIVERS.has(name(r))) {
        found.push(`${pkg.name}: reaches the database driver ${name(r)}`);
      }
    }
  }
  return found.sort();
}

function selfTest() {
  const fixture = join(ROOT, "scripts/fixtures/app-deps/Cargo.toml");
  const meta = metadata(fixture);
  // A database driver reached from an app is caught too: here, one added to the good app.
  const good = meta.packages.find((p) => p.name === "good-app").id;
  meta.packages.push({ id: "fake-sqlx", name: "sqlx", metadata: null });
  meta.resolve.nodes.push({ id: "fake-sqlx", deps: [] });
  meta.resolve.nodes.find((n) => n.id === good).deps.push({ name: "sqlx", pkg: "fake-sqlx" });
  const got = violations(meta);
  const want = [
    "bad-app: depends on scribant-store; an app may depend on scribant-sdk alone among Scribant's crates",
    "good-app: reaches the database driver sqlx",
    "sneaky-app: depends on helper; an app may depend on scribant-sdk alone among Scribant's crates",
    "sneaky-app: reaches scribant-store through its dependencies",
  ];
  if (JSON.stringify(got) !== JSON.stringify(want)) {
    console.error("app-deps self-test failed.\nwanted:\n  " + want.join("\n  ") + "\ngot:\n  " + got.join("\n  "));
    process.exit(1);
  }
  console.log(`app-deps self-test: the rule caught all ${want.length} forbidden dependencies, and nothing else.`);
}

if (process.argv.includes("--self-test")) {
  selfTest();
} else {
  const meta = metadata(join(ROOT, "Cargo.toml"));
  const apps = meta.packages.filter((p) => meta.workspace_members.includes(p.id) && p.metadata?.scribant?.app === true);
  const found = violations(meta);
  if (found.length > 0) {
    console.error("App crates must reach Scribant through the SDK alone (decision 0029):\n  " + found.join("\n  "));
    process.exit(1);
  }
  if (apps.length === 0) {
    console.error("No app crates found: the rule has nothing to check, which is a mistake.");
    process.exit(1);
  }
  console.log(`app-deps: ${apps.length} app crate(s), each depending on ${SDK} alone: ${apps.map((p) => p.name).join(", ")}.`);
}
