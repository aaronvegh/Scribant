/**
 * The console's sample org, for stories: Chat's people with their devices, someone invited and
 * someone who left, and a server with a release waiting and a job stopped. Invented, at Chat's
 * fixed time (Wednesday 18 November 2026, 14:06).
 */

import type { Decorator } from "@storybook/react-vite";

import { ChatEnvironmentProvider, personColor } from "../chat/environment.tsx";
import { at, environment, JONAS, LENA, MAYA, PRIYA, SAM } from "../chat/fixtures.tsx";
import type { AdminDevice, AdminPerson, AdminSpace, AuditEvent, ChainCheck, EmergencyRequest, Health, MailDomain, PolicyState } from "./types.ts";

export const ALEX = "0196a1e0-7000-7000-8000-000000000001";
export const RUTH = "0196a1e0-7000-7000-8000-000000000002";
export const OMAR = "0196a1e0-7000-7000-8000-000000000003";

export const adminPeople: readonly AdminPerson[] = [
  { id: SAM, name: "Sam Ortiz", email: "sam@northwind.example", role: "owner", state: "active", groups: ["Engineering", "Leads"], mailboxes: ["support@"], since: at(9, 0, -420), lastSeen: at(14, 2) },
  { id: MAYA, name: "Maya Chen", email: "maya@northwind.example", role: "admin", state: "active", groups: ["Engineering", "Design"], mailboxes: [], since: at(9, 0, -380), lastSeen: at(13, 40) },
  { id: JONAS, name: "Jonas Weber", email: "jonas@northwind.example", role: "member", state: "active", groups: ["Engineering"], mailboxes: ["support@"], since: at(9, 0, -300), lastSeen: at(11, 15) },
  { id: PRIYA, name: "Priya Nair", email: "priya@northwind.example", role: "member", state: "active", groups: ["Design"], mailboxes: [], since: at(9, 0, -210), lastSeen: at(17, 5, -1) },
  { id: LENA, name: "Lena Marsh", email: "lena@northwind.example", role: "auditor", state: "active", groups: ["Operations"], mailboxes: ["billing@"], since: at(9, 0, -150), lastSeen: at(9, 30, -3) },
  { id: ALEX, name: "Alex Moreau", email: "alex@northwind.example", role: "member", state: "invited", groups: ["Engineering"], mailboxes: [], since: at(10, 20, -1), lastSeen: null },
  { id: RUTH, name: "Ruth Adeyemi", email: "ruth@northwind.example", role: "member", state: "disabled", groups: ["Operations"], mailboxes: [], since: at(9, 0, -500), lastSeen: at(16, 0, -40) },
  { id: OMAR, name: "Omar Haddad", email: "omar@northwind.example", role: "member", state: "active", groups: ["Engineering"], mailboxes: [], since: at(9, 0, -2), lastSeen: at(8, 50) },
];

export const adminDevices: readonly AdminDevice[] = [
  { id: "d1", person: SAM, name: "Sam’s MacBook Pro", platform: "mac", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(9, 0, -420), lastSeen: at(14, 2) },
  { id: "d2", person: SAM, name: "Sam’s iPhone", platform: "iphone", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(9, 10, -400), lastSeen: at(12, 30) },
  { id: "d3", person: SAM, name: "build-01", platform: "cli", key: "software", state: "active", appVersion: "0.4.0", enrolled: at(15, 0, -90), lastSeen: at(3, 0) },
  { id: "d4", person: MAYA, name: "Maya’s MacBook Air", platform: "mac", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(9, 0, -380), lastSeen: at(13, 40) },
  { id: "d5", person: MAYA, name: "Maya’s iPad", platform: "ipad", key: "hardware", state: "active", appVersion: "0.3.2", enrolled: at(9, 0, -200), lastSeen: at(20, 0, -6) },
  { id: "d6", person: JONAS, name: "Studio iMac", platform: "mac", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(9, 0, -300), lastSeen: at(11, 15) },
  { id: "d7", person: PRIYA, name: "Priya’s MacBook Pro", platform: "mac", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(9, 0, -210), lastSeen: at(17, 5, -1) },
  { id: "d8", person: LENA, name: "Lena’s Mac mini", platform: "mac", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(9, 0, -150), lastSeen: at(9, 30, -3) },
  { id: "d9", person: OMAR, name: "Omar’s MacBook Pro", platform: "mac", key: "hardware", state: "active", appVersion: "0.4.0", enrolled: at(8, 40, -2), lastSeen: at(8, 50) },
  { id: "d10", person: OMAR, name: "Omar’s iPhone", platform: "iphone", key: "hardware", state: "waiting", appVersion: "0.4.0", enrolled: at(13, 55), lastSeen: null },
  { id: "d11", person: RUTH, name: "Ruth’s MacBook Air", platform: "mac", key: "hardware", state: "revoked", appVersion: "0.3.1", enrolled: at(9, 0, -500), lastSeen: at(16, 0, -40) },
];

export const health: Health = {
  version: "0.4.0",
  upgrade: {
    version: "0.4.1",
    published: at(16, 0, -1),
    notes: ["Mail: replies to a ticket keep its labels.", "Search: finds words in PDF files added before 0.4.", "Fixes a stopped job after a space is archived."],
  },
  backups: { lastGood: at(3, 0), schedule: "Every day at 03:00", target: "s3://northwind-backups/scribant", kept: 30, size: 412_000_000_000 },
  jobs: {
    waiting: 3,
    stopped: [{ id: "j1", kind: "mail.deliver_external", failures: 10, lastError: "smtp: 550 5.7.1 relay denied by mx.kestrel.example", since: at(9, 12) }],
  },
  indexLag: 4,
  storage: {
    used: 286_000_000_000,
    total: 500_000_000_000,
    parts: [
      { part: "files", bytes: 171_000_000_000 },
      { part: "mail", bytes: 58_000_000_000 },
      { part: "messages", bytes: 9_000_000_000 },
      { part: "search", bytes: 21_000_000_000 },
      { part: "backups", bytes: 27_000_000_000 },
    ],
  },
  testflight: { build: "0.4.0 (412)", expires: at(12, 0, 16) },
};

export const adminSpaces: readonly AdminSpace[] = [
  { id: "s1", name: "Platform", managers: [SAM, JONAS], audience: ["Engineering"], members: 5, items: 1_284, size: 96_000_000_000, activity: 412, lastActive: at(13, 58), created: at(9, 0, -410), archived: false },
  { id: "s2", name: "Website", managers: [PRIYA], audience: ["Design", "Engineering"], members: 6, items: 342, size: 31_000_000_000, activity: 88, lastActive: at(17, 5, -1), created: at(9, 0, -300), archived: false },
  { id: "s3", name: "Company", managers: [SAM, LENA], audience: ["Everyone"], members: 8, items: 214, size: 4_200_000_000, activity: 23, lastActive: at(9, 30, -3), created: at(9, 0, -420), archived: false },
  { id: "s4", name: "Clients", managers: [MAYA], audience: ["Leads", "Operations"], members: 3, items: 506, size: 38_000_000_000, activity: 61, lastActive: at(11, 0), created: at(9, 0, -260), archived: false },
  { id: "s5", name: "Northwind 2025 offsite", managers: [LENA], audience: ["Everyone"], members: 8, items: 47, size: 1_900_000_000, activity: 0, lastActive: at(12, 0, -190), created: at(9, 0, -330), archived: true },
];

export const policies: readonly PolicyState[] = [
  { id: "device-approval", value: { kind: "switch", on: true }, weaker: false, changed: { by: SAM, at: at(10, 0, -60) } },
  { id: "software-keys", value: { kind: "switch", on: true }, weaker: false, changed: null },
  { id: "wipe-after", value: { kind: "days", days: null }, weaker: true, changed: { by: MAYA, at: at(15, 20, -12) } },
  { id: "max-devices", value: { kind: "choice", choice: "none" }, weaker: false, changed: null },
  { id: "create-spaces", value: { kind: "choice", choice: "members" }, weaker: false, changed: null },
  { id: "send-external", value: { kind: "choice", choice: "mailboxes" }, weaker: false, changed: null },
  { id: "link-previews", value: { kind: "switch", on: true }, weaker: false, changed: null },
  { id: "read-receipts", value: { kind: "switch", on: true }, weaker: false, changed: null },
  { id: "trash-period", value: { kind: "days", days: 30 }, weaker: false, changed: null },
  { id: "emergency-second", value: { kind: "switch", on: true }, weaker: false, changed: { by: SAM, at: at(11, 0, -40) } },
  { id: "push-relay", value: { kind: "switch", on: true }, weaker: false, changed: null },
  { id: "update-delay", value: { kind: "choice", choice: "none" }, weaker: false, changed: null },
];

export const domains: readonly MailDomain[] = [
  {
    id: "m1",
    name: "northwind.example",
    verified: true,
    checked: at(6, 0),
    dkimSelector: "scribant-202606",
    records: [
      { kind: "MX", name: "northwind.example", type: "MX", value: "10 mail.northwind.example.", state: "passing", found: null },
      { kind: "SPF", name: "northwind.example", type: "TXT", value: "v=spf1 a:mail.northwind.example include:mailgun.org -all", state: "passing", found: null },
      { kind: "DKIM", name: "scribant-202606._domainkey.northwind.example", type: "TXT", value: "v=DKIM1; k=rsa; p=MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAu7x2…", state: "passing", found: null },
      { kind: "DMARC", name: "_dmarc.northwind.example", type: "TXT", value: "v=DMARC1; p=quarantine; rua=mailto:dmarc@northwind.example", state: "passing", found: null },
    ],
    addresses: [
      { address: "sam@northwind.example", mailbox: "Sam Ortiz" },
      { address: "support@northwind.example", mailbox: "support@" },
      { address: "billing@northwind.example", mailbox: "billing@" },
    ],
    quarantine: [
      { mailbox: "support@", held: 4 },
      { mailbox: "billing@", held: 1 },
    ],
    undeliverable: [{ address: "orders@fernwood-supply.example", until: at(9, 0, 22) }],
  },
  {
    id: "m2",
    name: "northwind.dev",
    verified: false,
    checked: at(13, 30),
    dkimSelector: "scribant-202611",
    records: [
      { kind: "MX", name: "northwind.dev", type: "MX", value: "10 mail.northwind.example.", state: "passing", found: null },
      { kind: "SPF", name: "northwind.dev", type: "TXT", value: "v=spf1 a:mail.northwind.example -all", state: "failing", found: "v=spf1 include:_spf.google.com ~all" },
      { kind: "DKIM", name: "scribant-202611._domainkey.northwind.dev", type: "TXT", value: "v=DKIM1; k=rsa; p=MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAq9d4…", state: "missing", found: null },
      { kind: "DMARC", name: "_dmarc.northwind.dev", type: "TXT", value: "v=DMARC1; p=quarantine", state: "passing", found: null },
    ],
    addresses: [],
    quarantine: [],
    undeliverable: [],
  },
];

export const chain: ChainCheck = { at: at(14, 0), rows: 48_213, broken: null };

export const auditEvents: readonly AuditEvent[] = [
  { id: "a1", at: at(13, 55), actor: OMAR, device: "Omar’s iPhone", action: "device.enrol", target: "Omar’s iPhone", detail: "Waiting for approval", request: null, hash: "b3f1 9c07 4e2a 81d6 0f5b c4e9 7a12 d830" },
  { id: "a2", at: at(13, 31), actor: MAYA, device: "Maya’s MacBook Air", action: "domain.check", target: "northwind.dev", detail: "SPF wrong, DKIM not set", request: null, hash: "71ac 02e8 9b44 d1f0 6c3a 58e7 2d91 a6b5" },
  { id: "a3", at: at(11, 42), actor: SAM, device: "Sam’s MacBook Pro", action: "emergency.read", target: "Clients / Kestrel contract.pdf", detail: null, request: "Sam Ortiz: Clients", hash: "0d6e 4f81 c2a9 73b0 e5d4 18fc 9a27 6b3e" },
  { id: "a4", at: at(11, 30), actor: SAM, device: "Sam’s MacBook Pro", action: "emergency.request", target: "Clients", detail: "24 hours", request: "Sam Ortiz: Clients", hash: "e8b2 6d1c 07f9 a4e3 52c0 9d8b 3f16 c7a4" },
  { id: "a5", at: at(9, 12), actor: null, device: null, action: "job.stopped", target: "mail.deliver_external", detail: "10 failures", request: null, hash: "4c93 b7e0 1a5d f268 8e04 c3b9 75a1 0d6f" },
  { id: "a6", at: at(16, 40, -1), actor: SAM, device: "Sam’s MacBook Pro", action: "person.invite", target: "Alex Moreau", detail: "Member, Engineering", request: null, hash: "9f2d 15e6 c840 b3a7 6d01 e9c5 28f4 7b3a" },
  { id: "a7", at: at(15, 20, -12), actor: MAYA, device: "Maya’s MacBook Air", action: "policy.change", target: "Wipe a device not seen for", detail: "30 days → Never", request: null, hash: "2a71 e0c9 5b38 f4d2 86e1 0c7b a95f 3d24" },
  { id: "a8", at: at(10, 5, -40), actor: SAM, device: "Sam’s MacBook Pro", action: "person.disable", target: "Ruth Adeyemi", detail: "Successor: Lena Marsh", request: null, hash: "c6e4 39a0 7f1b 2d85 e3c7 91b6 4a08 f5d2" },
];

export const requests: readonly EmergencyRequest[] = [
  { id: "r1", by: MAYA, target: "support@ mailbox", reason: "A customer says a refund was promised by Jonas, who is away until Monday. I need to find the thread.", hours: 24, asked: at(13, 50), state: "waiting", approver: null, until: null, actions: 0 },
  { id: "r2", by: SAM, target: "Clients", reason: "Kestrel's lawyer needs the signed contract today; Maya is on a flight.", hours: 24, asked: at(11, 30), state: "granted", approver: LENA, until: at(11, 40, 1), actions: 3 },
  { id: "r3", by: MAYA, target: "Platform / Runbooks", reason: "Incident at 02:00; the on-call runbook was in a folder I cannot see.", hours: 4, asked: at(2, 10, -21), state: "ended", approver: SAM, until: at(6, 10, -21), actions: 7 },
  { id: "r4", by: SAM, target: "Ruth Adeyemi’s files", reason: "Looking for last year's tax filings.", hours: 24, asked: at(10, 0, -39), state: "refused", approver: MAYA, until: null, actions: 0 },
];

/** Chat's people, with those only the console knows: someone invited, someone who left, someone new. */
export const withAdminPeople: Decorator = (Story) => (
  <ChatEnvironmentProvider value={{ ...environment, person: (id) => ({ name: adminPeople.find((p) => p.id === id)?.name ?? "Someone", color: personColor(id) }) }}>
    <Story />
  </ChatEnvironmentProvider>
);

/** A new org, just set up: its server running and its first Owner joined. */
export const starting = { address: "scribant.northwind.example", version: "0.5.0", done: ["server", "joined"] } as const;
