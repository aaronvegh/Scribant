import { useCallback, useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView } from "@scribant/bridge";
import type { NotificationLevel, NotificationPreferences } from "@scribant/ui";
import { msg, type Message } from "@scribant/ui/strings";

import { orgName, remembered } from "./accounts.ts";
import { useLive } from "./useLive.ts";

/** A level as the core gives it, if it is one. */
export function asLevel(level: string | null | undefined): NotificationLevel | null {
  return level === "everything" || level === "mentions" || level === "nothing" ? level : null;
}

/** The time zones this Mac knows, and its own. */
function zones(): { readonly all: readonly string[]; readonly mac: string } {
  const mac = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const all = Intl.supportedValuesOf("timeZone");
  return { all: all.includes("UTC") ? all : ["UTC", ...all], mac };
}

/**
 * The Notifications section's state (decision 0078): the orgs on this Mac, starting with the
 * one the main window last showed; the chosen org's settings and the level on its root, kept
 * live, so a change made on another device shows; and making changes.
 */
export function useNotificationSettings() {
  const [accounts, setAccounts] = useState<readonly AccountView[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(remembered);
  const [failure, setFailure] = useState<Message | null>(null);
  const [timeZones] = useState(zones);

  useEffect(() => {
    let live = true;
    bridge
      .accounts()
      .then((all) => {
        if (live) setAccounts(all);
      })
      .catch((error: unknown) => {
        console.error("listing the orgs for notification settings", error);
        if (live) setFailure(msg("notifications-not-loaded"));
      });
    return () => {
      live = false;
    };
  }, []);

  const account = accounts?.find((a) => a.id === chosen) ?? accounts?.[0] ?? null;
  const id = account?.id ?? "";
  const directory = useLive(id, account === null ? null : { kind: "directory" });
  const root = directory.state === "ready" ? (directory.value?.navigation.find((e) => e.parent === null)?.id ?? null) : null;
  const settings = useLive(id, account === null ? null : { kind: "notificationSettings" });
  const level = useLive(id, root === null ? null : { kind: "notificationLevel", container: root });

  const fail = useCallback((error: unknown) => {
    console.error("changing notification settings", error);
    setFailure(msg("notifications-not-saved"));
  }, []);

  const preferences: NotificationPreferences | null = settings.state === "ready" ? settings.value : null;

  return {
    orgs: (accounts ?? []).map((a) => ({ id: a.id, name: orgName(a) })),
    org: id,
    choose: setChosen,
    ready: account !== null && preferences !== null && root !== null && level.state === "ready",
    level: level.state === "ready" ? asLevel(level.value.level) : null,
    setLevel: (next: NotificationLevel) => {
      if (root !== null) bridge.setNotificationLevel(id, root, next).catch(fail);
    },
    preferences,
    setPreferences: (next: NotificationPreferences) => {
      bridge.setNotificationSettings(id, next).catch(fail);
    },
    timeZones: timeZones.all,
    macTimeZone: timeZones.mac,
    /** Whether this Mac has no org yet, so there is nothing to set. */
    none: accounts !== null && accounts.length === 0,
    failure,
    dismiss: () => setFailure(null),
  };
}
