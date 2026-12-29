// What a run of the release workflow builds (decision 0050): its channel, version and build
// number, and whether it is published.
//
//   push to main             Nightly   <workspace version>-nightly.<run>    published
//   tag v1.2.3               Stable    1.2.3                                published
//   tag v1.2.3-beta.4        Beta      1.2.3-beta.4                         published
//   anything else (a PR)     none      <workspace version>-nightly.<run>    built, signed and
//                                                                           notarized only
//
// A tag's version must be the workspace's (Cargo.toml), so a release is cut by raising that
// first. The build number is the workflow's run number, which only grows, so every release is
// newer than the one before it whatever its channel; Sparkle compares build numbers.
//
//   node scripts/release/version.mjs   (in CI: reads GITHUB_EVENT_NAME, GITHUB_REF and
//                                       GITHUB_RUN_NUMBER, and writes to GITHUB_OUTPUT)

import { appendFileSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** The workspace's version, from `[workspace.package]` in Cargo.toml. */
export function workspaceVersion(cargoToml) {
  const section = cargoToml.split(/^\[/m).find((s) => s.startsWith("workspace.package]"));
  const version = section?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (version === undefined || !/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error("Cargo.toml has no [workspace.package] version of the form 1.2.3");
  }
  return version;
}

/**
 * The release a run makes.
 * @param {{ event: string, ref: string, run: string, workspace: string }} run
 * @returns {{ channel: "stable" | "beta" | "nightly" | null, version: string, build: string, publish: boolean }}
 */
export function release({ event, ref, run, workspace }) {
  if (!/^[1-9]\d*$/.test(run)) {
    throw new Error(`${JSON.stringify(run)} is not a run number`);
  }
  const nightly = { version: `${workspace}-nightly.${run}`, build: run };
  if (event === "push" && ref === "refs/heads/main") {
    return { channel: "nightly", ...nightly, publish: true };
  }
  if (event === "push" && ref.startsWith("refs/tags/")) {
    const tag = ref.slice("refs/tags/".length);
    const match = tag.match(/^v(\d+\.\d+\.\d+)(?:-beta\.([1-9]\d*))?$/);
    if (match === null) {
      throw new Error(`the tag ${tag} is not a release: v1.2.3 or v1.2.3-beta.4`);
    }
    if (match[1] !== workspace) {
      throw new Error(`the tag ${tag} is not the workspace's version, ${workspace}: raise it in Cargo.toml first`);
    }
    return match[2] === undefined
      ? { channel: "stable", version: match[1], build: run, publish: true }
      : { channel: "beta", version: `${match[1]}-beta.${match[2]}`, build: run, publish: true };
  }
  return { channel: null, ...nightly, publish: false };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = new URL("../../", import.meta.url);
  const made = release({
    event: process.env.GITHUB_EVENT_NAME ?? "",
    ref: process.env.GITHUB_REF ?? "",
    run: process.env.GITHUB_RUN_NUMBER ?? "",
    workspace: workspaceVersion(readFileSync(new URL("Cargo.toml", root), "utf8")),
  });
  const lines = [
    `channel=${made.channel ?? ""}`,
    `version=${made.version}`,
    `build=${made.build}`,
    `publish=${made.publish}`,
  ];
  console.log(lines.join("\n"));
  if (process.env.GITHUB_OUTPUT) {
    appendFileSync(process.env.GITHUB_OUTPUT, lines.join("\n") + "\n");
  }
}
