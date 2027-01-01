// Tests of how a release's build reaches the public TestFlight group, against a small App
// Store Connect made here.
//
//   node --test scripts/release/testflight.test.mjs

import assert from "node:assert/strict";
import { generateKeyPairSync, verify } from "node:crypto";
import { test } from "node:test";

import { BUNDLE, GROUP, MAX_WHATS_NEW, add, check, client, token, whatsNew } from "./testflight.mjs";

const LINK = "https://testflight.apple.com/join/EXAMPLE";
const RELEASE = { version: "1.2.0", number: "57", notes: { summary: "Good.", changes: ["One.", "Two."] }, link: LINK };
const quiet = { wait: async () => {}, log: () => {} };

/** App Store Connect with one app: `states` are the build's, one for each time it is looked for. */
function store({ states = ["VALID"], external = "READY_FOR_BETA_SUBMISSION", group = {}, inGroup = false, written, notify = false } = {}) {
  const writes = [];
  const seen = { external, inGroup, looks: 0 };
  const ask = async (method, path, body) => {
    const url = new URL(path, "https://example.org");
    if (method !== "GET") {
      writes.push(`${method} ${url.pathname}`);
      if (url.pathname.endsWith("/relationships/builds")) {
        assert.deepEqual(body, { data: [{ type: "builds", id: "b" }] });
        seen.inGroup = true;
      }
      if (url.pathname === "/v1/betaAppReviewSubmissions") {
        assert.equal(body.data.relationships.build.data.id, "b");
        seen.external = "WAITING_FOR_BETA_REVIEW";
      }
      if (url.pathname.startsWith("/v1/betaBuildLocalizations")) seen.whatsNew = body.data.attributes.whatsNew;
      return null;
    }
    const build = (state) => ({ id: "b", type: "builds", attributes: { version: "57", processingState: state } });
    switch (url.pathname) {
      case "/v1/apps":
        return { data: [{ id: "a", attributes: { bundleId: BUNDLE, primaryLocale: "en-CA" } }] };
      case "/v1/betaGroups":
        return { data: [{ id: "g", attributes: { name: GROUP, isInternalGroup: false, publicLinkEnabled: true, publicLink: LINK, ...group } }] };
      case "/v1/builds": {
        if (url.searchParams.has("filter[betaGroups]")) return { data: seen.inGroup ? [build("VALID")] : [] };
        const state = states[Math.min(seen.looks, states.length - 1)];
        seen.looks += 1;
        return { data: state === null ? [] : [build(state)] };
      }
      case "/v1/builds/b/buildBetaDetail":
        return { data: { id: "d", attributes: { externalBuildState: seen.external, autoNotifyEnabled: notify } } };
      case "/v1/builds/b/betaBuildLocalizations":
        return { data: written === undefined ? [] : [{ id: "l", attributes: { locale: "en-CA", whatsNew: written } }] };
      default:
        throw new Error(`unexpected ${path}`);
    }
  };
  return { ask, writes, seen };
}

test("a release's build is waited for, described, added and submitted", async () => {
  const { ask, writes, seen } = store({ states: [null, "PROCESSING", "VALID"] });
  assert.equal(await add(ask, RELEASE, quiet), "WAITING_FOR_BETA_REVIEW");
  assert.equal(seen.looks, 3);
  assert.equal(seen.whatsNew, "Good.\n\n- One.\n- Two.");
  assert.deepEqual(writes, [
    "POST /v1/betaBuildLocalizations",
    "PATCH /v1/buildBetaDetails/d",
    "POST /v1/betaGroups/g/relationships/builds",
    "POST /v1/betaAppReviewSubmissions",
  ]);
});

test("run again, it changes nothing", async () => {
  for (const external of ["WAITING_FOR_BETA_REVIEW", "IN_BETA_REVIEW", "IN_BETA_TESTING"]) {
    const { ask, writes } = store({ external, inGroup: true, notify: true });
    assert.equal(await add(ask, RELEASE, quiet), external);
    assert.deepEqual(writes, []);
  }
});

test("an approved build that no tester has is not passed over in silence", async () => {
  const lines = [];
  const { ask } = store({ external: "BETA_APPROVED", inGroup: true });
  await add(ask, RELEASE, { ...quiet, log: (line) => lines.push(line) });
  assert.match(lines.at(-1), /^::warning::.*Notify Testers/);
});

test("a run that was cut off is finished by the next", async () => {
  const { ask, writes } = store({ inGroup: true, notify: true, written: "Good.\n\n- One.\n- Two." });
  await add(ask, RELEASE, quiet);
  assert.deepEqual(writes, ["POST /v1/betaAppReviewSubmissions"]);
});

test("a build that cannot go to testers is said, and nothing is changed", async () => {
  for (const [options, reason] of [
    [{ states: ["INVALID"] }, /could not process/],
    [{ states: ["PROCESSING"] }, /had not processed/],
    [{ external: "MISSING_EXPORT_COMPLIANCE" }, /MISSING_EXPORT_COMPLIANCE/],
    [{ external: "BETA_REJECTED" }, /BETA_REJECTED/],
    [{ group: { name: "Somebody else" } }, /its groups are Somebody else/],
    [{ group: { isInternalGroup: true } }, /internal group/],
    [{ group: { publicLinkEnabled: false } }, /link is off/],
    [{ group: { publicLink: "https://example.org/other" } }, /the website sends people to/],
  ]) {
    const { ask, writes } = store(options);
    await assert.rejects(add(ask, RELEASE, quiet), reason);
    assert.deepEqual(writes, []);
  }
});

test("the check only reads", async () => {
  const { ask, writes } = store({ inGroup: true });
  await check(ask, LINK, () => {});
  assert.deepEqual(writes, []);
});

test("What to Test keeps whole changes, within Apple's limit", () => {
  const text = whatsNew({ summary: "Good.", changes: Array.from({ length: 50 }, () => "x".repeat(300)) });
  assert.ok(text.length <= MAX_WHATS_NEW);
  assert.ok(text.split("\n").slice(2).every((line) => line.length === 302));
});

const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
const credentials = { key: privateKey.export({ type: "pkcs8", format: "pem" }), keyId: "K", issuer: "I" };

test("the token is one Apple takes", () => {
  const [head, body, signature] = token({ ...credentials, now: 1_000_000 }).split(".");
  const read = (part) => JSON.parse(Buffer.from(part, "base64url"));
  assert.deepEqual(read(head), { alg: "ES256", kid: "K", typ: "JWT" });
  assert.deepEqual(read(body), { iss: "I", iat: 1000, exp: 1600, aud: "appstoreconnect-v1" });
  assert.ok(verify("sha256", Buffer.from(`${head}.${body}`), { key: publicKey, dsaEncoding: "ieee-p1363" }, Buffer.from(signature, "base64url")));
});

test("a read is asked again when Apple is busy; a write and a refusal are not", async () => {
  const answers = (...list) => {
    const calls = [];
    return { calls, wait: async () => {}, fetch: async (url) => (calls.push(url), list.shift()()) };
  };
  const busy = () => new Response("busy", { status: 503 });
  const refused = () => new Response(JSON.stringify({ errors: [{ code: "FORBIDDEN", detail: "No." }] }), { status: 403 });

  const read = answers(busy, () => { throw new Error("cut off"); }, () => new Response('{"data":[]}'));
  assert.deepEqual(await client(credentials, read)("GET", "/v1/apps"), { data: [] });
  assert.equal(read.calls.length, 3);

  const write = answers(busy);
  await assert.rejects(client(credentials, write)("POST", "/v1/x", {}), /503/);
  assert.equal(write.calls.length, 1);

  const no = answers(refused);
  await assert.rejects(client(credentials, no)("GET", "/v1/apps"), /FORBIDDEN: No\..*role/);
  assert.equal(no.calls.length, 1);

  const empty = answers(() => new Response(null, { status: 204 }));
  assert.equal(await client(credentials, empty)("POST", "/v1/x", {}), null);
});
