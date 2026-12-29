import { useCallback, useEffect, useRef, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView, DeviceOfferView, DeviceView } from "@scribant/bridge";
import type { DeviceKind, DeviceOffer, DevicesOrg, OwnDevice } from "@scribant/ui";
import { msg, type Message } from "@scribant/ui/strings";

import { orgName, remembered } from "./accounts.ts";
import { grouped } from "./Enrol.tsx";
import { describe } from "./errors.ts";

/** How often the list is read again while a code is shown, to see the new device join. */
const WATCHING_MS = 4000;

function kind(platform: string): DeviceKind {
  return platform === "macos" ? "mac" : platform === "ipados" ? "ipad" : "iphone";
}

/**
 * Settings, Devices (spec 5.3, decision 0136): the person's devices in the chosen org, this one
 * first; a code for the next, offered as they ask and offered again as it runs out while it is
 * shown; and signing another out, once they have confirmed it. While the code is shown the list
 * is read again every few seconds, and once a new device has joined with it the code goes.
 */
export function useDevices(words: {
  readonly lastUsed: (when: Date) => string;
  readonly neverUsed: string;
}) {
  const [accounts, setAccounts] = useState<readonly AccountView[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(remembered);
  const [devices, setDevices] = useState<readonly DeviceView[] | null>(null);
  const [offer, setOffer] = useState<DeviceOfferView | null>(null);
  const [signingOut, setSigningOut] = useState<DeviceView | null>(null);
  const [failure, setFailure] = useState<Message | null>(null);
  // Ticks while the code is shown, so the minutes left are counted again.
  const [, setTick] = useState(0);

  useEffect(() => {
    let live = true;
    bridge
      .accounts()
      .then((all) => {
        if (live) setAccounts(all);
      })
      .catch((error: unknown) => {
        console.error("listing the orgs for devices", error);
        if (live) setFailure(msg("settings-devices-not-loaded"));
      });
    return () => {
      live = false;
    };
  }, []);

  const account = accounts?.find((a) => a.id === chosen) ?? accounts?.[0] ?? null;
  const id = account?.id ?? null;

  const read = useCallback(
    (quietly: boolean) => {
      if (id === null) return Promise.resolve(null);
      return bridge.ownDevices(id).then(
        (listed) => {
          setDevices(listed);
          return listed;
        },
        (error: unknown) => {
          console.error("listing this person's devices", error);
          if (!quietly) setFailure(describe(error));
          return null;
        },
      );
    },
    [id],
  );

  // A new org chosen: its list, and no code of the last one's.
  useEffect(() => {
    setDevices(null);
    setOffer(null);
    void read(false);
  }, [read]);

  const offering = useRef(false);
  const add = useCallback(() => {
    if (id === null || offering.current) return;
    offering.current = true;
    setFailure(null);
    bridge
      .offerADevice(id)
      .then(setOffer)
      .catch((error: unknown) => setFailure(describe(error)))
      .finally(() => {
        offering.current = false;
      });
  }, [id]);

  // While the code is shown: the minutes left, a new code as it runs out, and the list read again
  // to see the new device join, which ends the code's showing.
  const count = devices?.length ?? 0;
  useEffect(() => {
    if (offer === null) return;
    const timer = window.setInterval(() => {
      setTick((n) => n + 1);
      if (Date.parse(offer.expiresAt) <= Date.now()) {
        add();
        return;
      }
      void read(true).then((listed) => {
        if (listed !== null && listed.length > count) setOffer(null);
      });
    }, WATCHING_MS);
    return () => window.clearInterval(timer);
  }, [offer, read, count, add]);

  const own = (device: DeviceView): OwnDevice => ({
    id: device.id,
    name: device.name,
    kind: kind(device.platform),
    lastUsed: device.lastSeenAt === null ? words.neverUsed : words.lastUsed(new Date(device.lastSeenAt)),
    current: device.current,
  });

  const shownOffer: DeviceOffer | null =
    offer === null
      ? null
      : {
          modules: offer.modules,
          address: offer.address,
          code: offer.code,
          fingerprint: grouped(offer.fingerprint),
          // Counted from now, as the page draws: never from when Settings opened.
          minutes: Math.max(1, Math.ceil((Date.parse(offer.expiresAt) - Date.now()) / 60_000)),
        };

  return {
    orgs: (accounts ?? []).map((a): DevicesOrg => ({ id: a.id, name: orgName(a) })),
    org: id ?? undefined,
    choose: setChosen,
    /** Whether this device has no org yet, so there are no devices to show. */
    none: accounts !== null && accounts.length === 0,
    devices: devices === null ? null : devices.map(own),
    offer: shownOffer,
    add,
    done: () => setOffer(null),
    /** The device the person asked to sign out, until they confirm or not. */
    signingOut: signingOut === null ? null : own(signingOut),
    askToSignOut: (device: OwnDevice) => setSigningOut(devices?.find((d) => d.id === device.id) ?? null),
    keep: () => setSigningOut(null),
    signOut: () => {
      if (id === null || signingOut === null) return;
      const gone = signingOut;
      setSigningOut(null);
      bridge
        .signOutDevice(id, gone.id)
        .then(() => read(false))
        .catch((error: unknown) => setFailure(describe(error)));
    },
    failure,
    dismiss: () => setFailure(null),
  };
}
