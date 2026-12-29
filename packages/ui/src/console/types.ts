/**
 * What the admin console shows (spec 10.1, the Phase 4 plan's step 10): the org's people, their
 * devices, its spaces, policies, mail domains, audit log, emergency access and the server's
 * health. A first draft, for the mockups (plan step 2); the server's own types replace these
 * when the console is built.
 */

/** The console's areas, in the order its navigation lists them. */
export const AREAS = ["start", "people", "devices", "spaces", "policies", "mail-domains", "audit", "emergency", "health"] as const;
export type ConsoleArea = (typeof AREAS)[number];

/** Who may open the console, and so what each sees (spec 4.11, 10.1). */
export type ConsoleRole = "owner" | "admin" | "auditor";

/**
 * The areas a role may open: an Auditor sees the audit log alone. Getting started shows until
 * an Owner or Admin hides it.
 */
export function areasFor(role: ConsoleRole, starting = false): readonly ConsoleArea[] {
  if (role === "auditor") return ["audit"];
  return starting ? AREAS : AREAS.filter((a) => a !== "start");
}

/** What a new org's first Owner does after setup, in the order Getting started lists it. */
export type StartStep = "server" | "joined" | "backups" | "phone" | "invite" | "mail" | "policies";

export interface StartState {
  readonly address: string;
  readonly version: string;
  /** The steps done. */
  readonly done: readonly StartStep[];
}

export type OrgRole = "owner" | "admin" | "auditor" | "member";

export type PersonState = "active" | "invited" | "disabled";

export interface AdminPerson {
  readonly id: string;
  readonly name: string;
  readonly email: string;
  readonly role: OrgRole;
  readonly state: PersonState;
  readonly groups: readonly string[];
  /** The role mailboxes they answer. */
  readonly mailboxes: readonly string[];
  /** When they joined, or were invited. */
  readonly since: string;
  /** When one of their devices last connected; null if none has. */
  readonly lastSeen: string | null;
}

export type DevicePlatform = "mac" | "iphone" | "ipad" | "cli";

/** Where a device's key lives (spec 5.3): the Secure Enclave, or software, which is labelled. */
export type KeyKind = "hardware" | "software";

export type DeviceState = "active" | "waiting" | "revoked";

export interface AdminDevice {
  readonly id: string;
  readonly person: string;
  readonly name: string;
  readonly platform: DevicePlatform;
  readonly key: KeyKind;
  readonly state: DeviceState;
  readonly appVersion: string;
  readonly enrolled: string;
  readonly lastSeen: string | null;
}

/** One check of the server's health: how it stands, and the figures behind it. */
export type HealthTone = "good" | "warning" | "bad";

export interface Health {
  readonly version: string;
  /** A newer release, when one is waiting. */
  readonly upgrade: { readonly version: string; readonly published: string; readonly notes: readonly string[] } | null;
  readonly backups: {
    readonly lastGood: string | null;
    readonly schedule: string;
    readonly target: string;
    readonly kept: number;
    readonly size: number;
  };
  readonly jobs: { readonly waiting: number; readonly stopped: readonly StoppedJob[] };
  readonly indexLag: number;
  readonly storage: { readonly used: number; readonly total: number; readonly parts: readonly { readonly part: StoragePart; readonly bytes: number }[] };
  /** The iPhone app's newest build for outside testers, which expires after 90 days (decision 0162). */
  readonly testflight: { readonly build: string; readonly expires: string };
}

export type StoragePart = "files" | "mail" | "messages" | "search" | "backups";

export interface StoppedJob {
  readonly id: string;
  readonly kind: string;
  readonly failures: number;
  readonly lastError: string;
  readonly since: string;
}

export interface AdminSpace {
  readonly id: string;
  readonly name: string;
  readonly managers: readonly string[];
  /** The groups and people who may see it, by name. */
  readonly audience: readonly string[];
  readonly members: number;
  readonly items: number;
  readonly size: number;
  /** Changes in the last 30 days. */
  readonly activity: number;
  readonly lastActive: string;
  readonly created: string;
  readonly archived: boolean;
}

/** A policy's value: on or off, a number of days, or one of a set of choices. */
export type PolicyValue = { readonly kind: "switch"; readonly on: boolean } | { readonly kind: "days"; readonly days: number | null } | { readonly kind: "choice"; readonly choice: string };

/** The policies of features that exist (spec 10.2), by id. */
export type PolicyId =
  | "device-approval"
  | "software-keys"
  | "wipe-after"
  | "max-devices"
  | "create-spaces"
  | "send-external"
  | "link-previews"
  | "read-receipts"
  | "trash-period"
  | "emergency-second"
  | "push-relay"
  | "update-delay";

export interface PolicyState {
  readonly id: PolicyId;
  readonly value: PolicyValue;
  /** Whether this value is weaker than the safe default, which the console warns of. */
  readonly weaker: boolean;
  /** Who last changed it, and when; null while it has its default. */
  readonly changed: { readonly by: string; readonly at: string } | null;
}

export type RecordState = "passing" | "failing" | "missing";

export interface DnsRecord {
  readonly kind: "MX" | "SPF" | "DKIM" | "DMARC";
  readonly name: string;
  readonly type: "MX" | "TXT";
  readonly value: string;
  readonly state: RecordState;
  /** What DNS gave instead, when it does not match. */
  readonly found: string | null;
}

export interface MailDomain {
  readonly id: string;
  readonly name: string;
  readonly verified: boolean;
  readonly checked: string;
  readonly records: readonly DnsRecord[];
  readonly dkimSelector: string;
  /** The external addresses mailboxes send from on this domain. */
  readonly addresses: readonly { readonly address: string; readonly mailbox: string }[];
  /** Mail held in quarantine, by mailbox: only the mailbox's people may read it. */
  readonly quarantine: readonly { readonly mailbox: string; readonly held: number }[];
  /** Addresses that bounced three times, which mail is not sent to for 30 days. */
  readonly undeliverable: readonly { readonly address: string; readonly until: string }[];
}

export interface AuditEvent {
  readonly id: string;
  readonly at: string;
  /** Who did it: a person, or the server itself. */
  readonly actor: string | null;
  readonly device: string | null;
  readonly action: string;
  /** What it was done to, by name. */
  readonly target: string;
  readonly detail: string | null;
  /** The emergency access request it was done under. */
  readonly request: string | null;
  readonly hash: string;
}

export interface ChainCheck {
  readonly at: string;
  readonly rows: number;
  /** The first row that does not follow from the one before, if any. */
  readonly broken: string | null;
}

export type RequestState = "waiting" | "granted" | "refused" | "ended";

export interface EmergencyRequest {
  readonly id: string;
  readonly by: string;
  /** What access is asked to: a space, a folder, a mailbox. */
  readonly target: string;
  readonly reason: string;
  readonly hours: number;
  readonly asked: string;
  readonly state: RequestState;
  readonly approver: string | null;
  /** When the grant ends, or ended. */
  readonly until: string | null;
  /** What was done under it: audited actions. */
  readonly actions: number;
}
