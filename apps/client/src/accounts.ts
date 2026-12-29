/**
 * What the shell shows of each account (spec 9.4, decision 0044), kept apart from React so that
 * it is tested on its own.
 */
import type { AccountView, ConnectionView, ObjectView, Refusal } from "@scribant/bridge";
import type { SwitcherOrg } from "@scribant/ui";
import { orgColor } from "@scribant/ui/org-color";
import { msg, type Message } from "@scribant/ui/strings";

/** How the connection is doing, in a few words. */
export function connectionText(c: ConnectionView): Message {
  switch (c.kind) {
    case "connecting":
      return msg("status-connecting");
    case "catchingUp":
      return msg("status-catching-up");
    case "live":
      return msg("status-up-to-date");
    case "offline":
      return msg("status-offline", { seconds: c.retryInSeconds });
    case "orgKeyMismatch":
      return msg("status-key-changed");
    case "waitingForApproval":
      return msg("status-waiting-for-approval");
    case "signInRefused":
      return msg("status-sign-in-refused");
  }
}

/** One line for the switcher: the connection when it is not live, else what waits. */
export function statusText(account: AccountView): Message {
  if (account.connection.kind !== "live") {
    return connectionText(account.connection);
  }
  if (account.pending > 0) {
    return msg("status-waiting", { count: account.pending });
  }
  return msg("status-up-to-date");
}

/** The orgs as the switcher lists them, in the order they were added. */
export function switcherOrgs(accounts: readonly AccountView[], t: (message: Message) => string): SwitcherOrg[] {
  return accounts.map((a) => ({
    id: a.id,
    name: orgName(a),
    color: orgColor(a.orgFingerprint),
    status: t(statusText(a)),
  }));
}

/** The org's name, or its address until the directory names it. */
export function orgName(account: AccountView): string {
  return account.orgName === "" ? account.host : account.orgName;
}

/** The account to show: the one wanted if it is still here, else the first. */
export function currentAccount(accounts: readonly AccountView[], wanted: string | null): AccountView | null {
  return accounts.find((a) => a.id === wanted) ?? accounts[0] ?? null;
}

/** Why the server refused a change, for the person who made it. */
export function refusalText(r: Refusal): Message {
  switch (r.kind) {
    case "conflict":
      return msg("refused-conflict");
    case "denied":
      return msg("refused-denied", { verb: r.verb });
    case "invalid":
      return msg("refused-invalid", { errors: r.errors.join("; ") });
    case "notFound":
      return msg("refused-not-found");
    case "blocked":
      return msg("refused-blocked");
    case "refused":
      return msg("refused-by-app", { reason: r.reason });
  }
}

/** An object's name, title or subject, as people know it, or what to say in its place. */
export function objectName(object: ObjectView | null): string | Message {
  if (object === null) {
    return msg("object-gone");
  }
  return ownName(object) ?? msg("object-untitled");
}

/** An object's own name, title or subject, if it has one. */
export function ownName(object: ObjectView): string | null {
  for (const field of ["name", "title", "subject"]) {
    const value = object.body[field];
    if (typeof value === "string" && value.trim() !== "") {
      return value;
    }
  }
  return null;
}

/** Where the account last shown is remembered between launches, and for the Settings window. */
const CURRENT_KEY = "coldline.currentAccount";

export function remembered(): string | null {
  try {
    return window.localStorage.getItem(CURRENT_KEY);
  } catch {
    return null;
  }
}

export function remember(account: string): void {
  try {
    window.localStorage.setItem(CURRENT_KEY, account);
  } catch {
    // Not remembered: the first org shows at the next launch.
  }
}

/** Whether Home shows every org together, remembered between launches (decision 0078). */
const EVERY_ORG_KEY = "coldline.homeEveryOrg";

export function everyOrgShown(): boolean {
  try {
    return window.localStorage.getItem(EVERY_ORG_KEY) === "true";
  } catch {
    return false;
  }
}

export function showEveryOrg(on: boolean): void {
  try {
    window.localStorage.setItem(EVERY_ORG_KEY, String(on));
  } catch {
    // Not remembered: Home shows the current org at the next launch.
  }
}
