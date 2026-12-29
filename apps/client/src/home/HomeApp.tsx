/**
 * Home, as an app tab (spec 8.6, decision 0078): what needs the person and their lists, from each
 * org's `home` live query, named with that org's directory. It shows the current org at first;
 * with more than one org on the Mac, a switch shows every org together. Opening an item brings
 * forward the app that shows it, in its org.
 */

import type { AccountView, DirectoryView } from "@scribant/bridge";
import { conversationTitle, HomePage, orgColor, useStrings, type AppView, type HomeItem, type ShellApp } from "@scribant/ui";
import { useEffect, useMemo, useState } from "react";

import * as measure from "../measure.ts";
import { orgName } from "../accounts.ts";
import { personIn } from "../mail/environment.ts";
import { useLiveEach } from "../useLive.ts";
import { homeShown, type HomeSource, type Opening } from "./home.ts";

export interface HomeAppProps {
  /** The org showing. */
  readonly account: AccountView;
  /** Every org on this Mac. */
  readonly accounts: readonly AccountView[];
  /** Whether every org shows together, and changing it. */
  readonly everyOrg: boolean;
  readonly onEveryOrg: (on: boolean) => void;
  /** How the apps Home's items open in are shown. */
  readonly apps: { readonly chat: ShellApp; readonly mail: ShellApp; readonly issues: ShellApp; readonly docs: ShellApp };
  /** Opens an object in the app that shows it, in its org. */
  readonly onOpen: (opening: Opening) => void;
}

/** The time now, a minute at a time: the greeting follows the part of the day. */
function useMinute(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

export function useHomeApp({ account, accounts, everyOrg, onEveryOrg, apps, onOpen }: HomeAppProps): AppView {
  const t = useStrings();
  const now = useMinute();
  const together = everyOrg && accounts.length > 1;
  const shown = useMemo(() => (together ? accounts : [account]), [together, accounts, account]);
  const ids = useMemo(() => shown.map((a) => a.id), [shown]);
  const overviews = useLiveEach(ids, { kind: "home" });
  const directories = useLiveEach(ids, { kind: "directory" });
  useEffect(() => {
    if (shown.every((a) => overviews.has(a.id))) measure.usable();
  }, [shown, overviews]);
  const someone = t("mail-app-someone");

  const home = useMemo(() => {
    // Until every org shown has its lists, the page says it is loading, so nothing jumps.
    if (shown.some((a) => !overviews.has(a.id))) return null;
    const sources = shown.flatMap((a): HomeSource[] => {
      const overview = overviews.get(a.id);
      if (overview === undefined) return [];
      const person = personIn((directories.get(a.id) as DirectoryView | null | undefined) ?? null, someone);
      return [
        {
          account: a.id,
          org: together ? { id: a.id, name: orgName(a), color: orgColor(a.orgFingerprint) } : null,
          overview,
          person,
          title: (c) => conversationTitle(c, person, t),
          container: (entry) => (entry.kind === "myFiles" ? t("docs-app-mine") : entry.kind === "templates" ? t("docs-app-templates") : entry.name),
        },
      ];
    });
    return homeShown(sources);
  }, [shown, overviews, directories, someone, together, t]);

  const open = (item: HomeItem): void => {
    const opening = home?.openings.get(item.key);
    if (opening !== undefined) onOpen(opening);
  };

  return {
    title: t("home-app-name"),
    content: (
      <HomePage
        name={account.userName}
        now={now}
        data={home?.data ?? null}
        apps={apps}
        onOpen={open}
        {...(accounts.length > 1 ? { everyOrg: { on: everyOrg, onChange: onEveryOrg } } : {})}
      />
    ),
  };
}
