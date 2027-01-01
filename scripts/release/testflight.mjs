// Gives a release's iPhone and iPad build to the public TestFlight group (decisions 0138,
// 0162), once App Store Connect has processed the upload: it writes What to Test from the
// release's notes, adds the build to the group, and submits it to Beta App Review. When Apple
// approves it, TestFlight tells the testers by itself.
//
// Each step looks first at what is already so, and a build that is in the group and submitted
// stays as it is. So a run that was cut off is simply run again.
//
//   node scripts/release/testflight.mjs check              reads the group, changes nothing
//   node scripts/release/testflight.mjs add 0.8.0 431      a version and its build number
//
// The key comes from APPLE_API_KEY_P8, APPLE_API_KEY_ID and APPLE_API_ISSUER.

import { createPrivateKey, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { setTimeout as pause } from "node:timers/promises";
import { fileURLToPath } from "node:url";

import { readNotes } from "./feed.mjs";

export const BUNDLE = "com.innoveghtive.Coldline";
export const GROUP = "External Testers";
/** What App Store Connect takes as What to Test. */
export const MAX_WHATS_NEW = 4000;
const HOST = "https://api.appstoreconnect.apple.com";
const EVERY = 30_000;
/** Apple usually processes a build in minutes; now and then it takes most of an hour. */
const TRIES = 100;

/** States in which the build has been submitted, or needs no review. */
const SUBMITTED = [
  "WAITING_FOR_BETA_REVIEW",
  "IN_BETA_REVIEW",
  "BETA_APPROVED",
  "READY_FOR_BETA_TESTING",
  "IN_BETA_TESTING",
];

/** A token for one request. Apple refuses one that lives longer than 20 minutes. */
export function token({ key, keyId, issuer, now = Date.now() }) {
  const part = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const seconds = Math.floor(now / 1000);
  const head = part({ alg: "ES256", kid: keyId, typ: "JWT" });
  const body = part({ iss: issuer, iat: seconds, exp: seconds + 600, aud: "appstoreconnect-v1" });
  const signature = sign("sha256", Buffer.from(`${head}.${body}`), {
    key: createPrivateKey(key),
    dsaEncoding: "ieee-p1363",
  });
  return `${head}.${body}.${signature.toString("base64url")}`;
}

/** Asks App Store Connect, and says in its own words why it refused. */
export function client(credentials, { fetch = globalThis.fetch, wait = pause } = {}) {
  return async function ask(method, path, body) {
    for (let attempt = 1; ; attempt += 1) {
      let response;
      let failure;
      try {
        response = await fetch(HOST + path, {
          method,
          headers: {
            authorization: `Bearer ${token(credentials)}`,
            ...(body === undefined ? {} : { "content-type": "application/json" }),
          },
          body: body === undefined ? undefined : JSON.stringify(body),
          signal: AbortSignal.timeout(60_000),
        });
        if (response.ok) {
          const text = await response.text();
          return text === "" ? null : JSON.parse(text);
        }
        const text = await response.text();
        failure = `${response.status} ${reasons(text)}`;
      } catch (error) {
        failure = error.message;
      }
      // Only a read is asked again: a write that got no answer may have been done.
      const passing = response === undefined || response.ok || response.status === 429 || response.status >= 500;
      if (method !== "GET" || !passing || attempt === 4) {
        const role = response?.status === 403 ? " (does the key's role let it manage TestFlight's external groups?)" : "";
        throw new Error(`App Store Connect refused ${method} ${path.split("?")[0]}: ${failure}${role}`);
      }
      await wait(5_000 * attempt);
    }
  };
}

function reasons(text) {
  try {
    return JSON.parse(text).errors.map((e) => [e.code, e.detail ?? e.title].join(": ")).join("; ");
  } catch {
    return text.slice(0, 300);
  }
}

const query = (path, values) => `${path}?${new URLSearchParams(values)}`;

/** The app and its public group, which must be the one the website sends people to. */
export async function findGroup(ask, link) {
  const app = (await ask("GET", query("/v1/apps", { "filter[bundleId]": BUNDLE }))).data
    .find((a) => a.attributes.bundleId === BUNDLE);
  if (app === undefined) {
    throw new Error(`the key sees no app ${BUNDLE}`);
  }
  const groups = (await ask("GET", query("/v1/betaGroups", { "filter[app]": app.id, limit: "200" }))).data;
  const named = groups.filter((g) => g.attributes.name === GROUP);
  if (named.length !== 1) {
    throw new Error(`the app has ${named.length} groups named ${GROUP}; its groups are ${groups.map((g) => g.attributes.name).join(", ")}`);
  }
  const { isInternalGroup, publicLinkEnabled, publicLink } = named[0].attributes;
  if (isInternalGroup) {
    throw new Error(`${GROUP} is an internal group, which has no public link`);
  }
  if (!publicLinkEnabled || publicLink !== link) {
    throw new Error(`${GROUP}'s public link is ${publicLinkEnabled ? publicLink : "off"}, and the website sends people to ${link}`);
  }
  return { app, group: named[0] };
}

/** The release's summary and changes, as many whole changes as fit. */
export function whatsNew({ summary, changes }) {
  let text = `${summary}\n`;
  for (const change of changes) {
    const next = `${text}\n- ${change}`;
    if (next.length > MAX_WHATS_NEW) break;
    text = next;
  }
  return text.trim();
}

const findBuild = async (ask, app, version, build) =>
  (await ask("GET", query("/v1/builds", {
    "filter[app]": app.id,
    "filter[version]": build,
    "filter[preReleaseVersion.version]": version,
    "filter[preReleaseVersion.platform]": "IOS",
  }))).data[0];

const betaDetail = async (ask, build) => (await ask("GET", `/v1/builds/${build.id}/buildBetaDetail`)).data;

/** Waits until App Store Connect has processed the build, and returns it with its state. */
async function processed(ask, app, version, number, { wait, log }) {
  let last;
  for (let attempt = 0; attempt < TRIES; attempt += 1) {
    if (attempt > 0) await wait(EVERY);
    const build = await findBuild(ask, app, version, number);
    let state = build?.attributes.processingState ?? "not listed yet";
    if (state === "FAILED" || state === "INVALID") {
      throw new Error(`App Store Connect could not process ${version} (${number}): ${state}. Its email to the account says why`);
    }
    if (state === "VALID") {
      const detail = await betaDetail(ask, build);
      state = detail.attributes.externalBuildState;
      if (state !== "PROCESSING") return { build, detail, state };
    }
    if (state !== last) log(`${version} (${number}): ${state}`);
    last = state;
  }
  throw new Error(`App Store Connect had not processed ${version} (${number}) in ${(TRIES * EVERY) / 60_000} minutes: run this again later`);
}

/** Gives the build to the group. Returns the state it is left in. */
export async function add(ask, { version, number, notes, link }, { wait = pause, log = console.log } = {}) {
  const { app, group } = await findGroup(ask, link);
  const { build, detail, state } = await processed(ask, app, version, number, { wait, log });
  if (state !== "READY_FOR_BETA_SUBMISSION" && !SUBMITTED.includes(state)) {
    throw new Error(`${version} (${number}) cannot go to testers: it is ${state}`);
  }

  // Apple reads What to Test as it reviews, so it is written before the build is submitted.
  if (state === "READY_FOR_BETA_SUBMISSION") {
    const locale = app.attributes.primaryLocale;
    const attributes = { whatsNew: whatsNew(notes) };
    const written = (await ask("GET", `/v1/builds/${build.id}/betaBuildLocalizations`)).data
      .find((l) => l.attributes.locale === locale);
    if (written === undefined) {
      await ask("POST", "/v1/betaBuildLocalizations", {
        data: {
          type: "betaBuildLocalizations",
          attributes: { locale, ...attributes },
          relationships: { build: { data: { type: "builds", id: build.id } } },
        },
      });
    } else if (written.attributes.whatsNew !== attributes.whatsNew) {
      await ask("PATCH", `/v1/betaBuildLocalizations/${written.id}`, {
        data: { type: "betaBuildLocalizations", id: written.id, attributes },
      });
    }
  }
  // Without this, an approved build waits for someone to press Start Testing.
  if (!detail.attributes.autoNotifyEnabled) {
    await ask("PATCH", `/v1/buildBetaDetails/${detail.id}`, {
      data: { type: "buildBetaDetails", id: detail.id, attributes: { autoNotifyEnabled: true } },
    });
  }

  const holds = (await ask("GET", query("/v1/builds", { "filter[betaGroups]": group.id, "filter[version]": number }))).data;
  if (!holds.some((b) => b.id === build.id)) {
    await ask("POST", `/v1/betaGroups/${group.id}/relationships/builds`, { data: [{ type: "builds", id: build.id }] });
    log(`${version} (${number}) is in ${GROUP}`);
  } else {
    log(`${version} (${number}) was in ${GROUP} already`);
  }

  // Read again: what was true before the build joined the group may not be now.
  let now = (await betaDetail(ask, build)).attributes.externalBuildState;
  if (now === "READY_FOR_BETA_SUBMISSION") {
    await ask("POST", "/v1/betaAppReviewSubmissions", {
      data: {
        type: "betaAppReviewSubmissions",
        relationships: { build: { data: { type: "builds", id: build.id } } },
      },
    });
    log(`${version} (${number}) is submitted to Beta App Review`);
    now = "WAITING_FOR_BETA_REVIEW";
  }
  if (!SUBMITTED.includes(now)) {
    throw new Error(`${version} (${number}) is in ${GROUP}, but it is ${now}`);
  }
  // Approved, and with nobody yet: App Store Connect calls it Ready to Test. Either the group
  // has no testers, or the build was approved before they were to be told by themselves.
  if (now === "BETA_APPROVED") {
    log(`::warning::${version} (${number}) is approved, but no tester has it. If ${GROUP} has testers, press Notify Testers beside the build in App Store Connect, TestFlight.`);
  }
  return now;
}

/** Reads the group and its newest builds, and changes nothing. */
export async function check(ask, link, log = console.log) {
  const { app, group } = await findGroup(ask, link);
  log(`${GROUP} is there, with the public link the website gives.`);
  const show = async (what, filter) => {
    const page = await ask("GET", query("/v1/builds", {
      ...filter,
      sort: "-uploadedDate",
      limit: "5",
      include: "preReleaseVersion,buildBetaDetail",
    }));
    const included = new Map((page.included ?? []).map((i) => [`${i.type}/${i.id}`, i.attributes]));
    const of = (build, name) => {
      const to = build.relationships?.[name]?.data;
      return to ? included.get(`${to.type}/${to.id}`) : undefined;
    };
    log(`${what}:`);
    for (const build of page.data) {
      const detail = of(build, "buildBetaDetail");
      const told = detail?.autoNotifyEnabled ? "tells testers by itself" : "waits for Notify Testers";
      log(`  ${of(build, "preReleaseVersion")?.version} (${build.attributes.version}): ${detail?.externalBuildState}, ${told}`);
    }
  };
  await show("Its newest builds", { "filter[betaGroups]": group.id });
  await show("The newest uploads", { "filter[app]": app.id });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [what, version, number, ...rest] = process.argv.slice(2);
  const adding = what === "add" && /^\d+\.\d+\.\d+$/.test(version ?? "") && /^[1-9]\d*$/.test(number ?? "") && rest.length === 0;
  if (!adding && !(what === "check" && version === undefined)) {
    console.error("usage: testflight.mjs check | add <version> <build number>");
    process.exit(2);
  }
  const { APPLE_API_KEY_P8: key, APPLE_API_KEY_ID: keyId, APPLE_API_ISSUER: issuer } = process.env;
  if (!key || !keyId || !issuer) {
    console.error("::error::The APPLE_API_KEY_P8, APPLE_API_KEY_ID and APPLE_API_ISSUER secrets are not set.");
    process.exit(1);
  }
  const root = new URL("../../", import.meta.url);
  const link = JSON.parse(readFileSync(new URL("website/site.json", root), "utf8")).testflight;
  const ask = client({ key, keyId, issuer });
  try {
    if (adding) {
      const notes = readNotes(readFileSync(new URL(`docs/releases/${version}.md`, root), "utf8"), version);
      console.log(`${version} (${number}): ${await add(ask, { version, number, notes, link })}`);
    } else {
      await check(ask, link);
    }
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exit(1);
  }
}
