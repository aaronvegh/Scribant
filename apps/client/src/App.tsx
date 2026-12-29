import { Bug, FileText, House, Mail, MessageCircle, Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView, EnrolmentLinkView, HomeOverview, JsonValue, ShellTint } from "@scribant/bridge";
import {
  Banner,
  Button,
  Dialog,
  emptyQuery,
  msg,
  OrgProgress,
  PressMenuProvider,
  RowSwipeProvider,
  Sheet,
  UndoSystemProvider,
  Shell,
  useShellState,
  useStrings,
  type AppView,
  type Device,
  type Message,
  type ShellAction,
  type ShellApp,
  type ShellProps,
  type ShellState,
} from "@scribant/ui";

import { currentAccount, everyOrgShown, orgName, remember, remembered, showEveryOrg, switcherOrgs } from "./accounts.ts";
import { useShownGetting } from "./getting.ts";
import { Enrol } from "./Enrol.tsx";
import { Join } from "./Join.tsx";
import { describe } from "./errors.ts";
import { mainMenu, menuAction, menuBar, stepApp, type AppCommand, type AppCommands, type MenuAction } from "./menu.ts";
import { OsNotifications } from "./OsNotifications.tsx";
import { shown } from "./appearance.ts";
import { tintOf, type IosChrome } from "./system/chrome.ts";
import { iosShell, PAGE_ROLE, usePlatform, useSafeAreas, useSurroundings } from "./system/useIosShell.ts";
import { columnLink, type ColumnLink } from "./system/columns.ts";
import { useAppearance } from "./useAppearance.ts";
import { useContextMenu } from "./useContextMenu.ts";
import { useFullScreen } from "./useFullScreen.ts";
import { useChatApp, type ChatOpener } from "./chat/ChatApp.tsx";
import { DOCUMENT, FILE, FOLDER, TEMPLATES, useDocsApp, type DocsOpener } from "./docs/DocsApp.tsx";
import { ISSUE, ISSUE_COMMENT, ISSUE_LIST, MILESTONE, useIssuesApp, type IssuesOpener } from "./issues/IssuesApp.tsx";
import { MAIL_ITEM, MAILBOX, useMailApp, type MailOpener } from "./mail/MailApp.tsx";
import { isMessageWindow } from "./mail/message.ts";
import { useFrontMessage } from "./mail/windows.ts";
import { useHomeApp } from "./home/HomeApp.tsx";
import type { Opening } from "./home/home.ts";
import { useSearchApp, type SearchOpener } from "./search/SearchApp.tsx";
import { resultOver } from "./search/resultLevels.ts";
import { useViewing } from "./viewing.tsx";
import { useLive } from "./useLive.ts";
import { useQuickSwitcher } from "./search/switcher.tsx";

/** Home and Search (step 17), Chat (Phase 1 step 13), Mail (step 16), Issues (Phase 2 step 9) and Docs (step 14); the others follow in their steps. */
const HOME = "home";
const CHAT = "chat";
const MAIL = "mail";
const DOCS = "docs";
const ISSUES = "issues";
const SEARCH = "search";
const SPACE = "coldline.space";
const MY_FILES = "coldline.files.my_files";
/** What Docs shows: its documents, and the files and folders in spaces, My files and templates. */
const DOCS_TYPES: ReadonlySet<string> = new Set([DOCUMENT, FOLDER, TEMPLATES, MY_FILES]);
/** The containers whose files Docs shows; a file elsewhere, as in a message, opens in its app. */
const DOCS_PLACES: ReadonlySet<string> = new Set([SPACE, FOLDER, TEMPLATES, MY_FILES]);


/**
 * The app (spec 9.4, 9.6): the shell, with an org switcher under the avatar holding every org
 * this device is enrolled in. On first run, before any org, it is the enrolment flow.
 */
export function App(): ReactNode {
  const t = useStrings();
  useContextMenu();
  const [accounts, setAccounts] = useState<readonly AccountView[] | null>(null);
  const [wanted, setWanted] = useState<string | null>(remembered);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<AccountView | null>(null);
  const [notice, setNotice] = useState<Message | null>(null);
  // An invitation's link opened from outside, until it is joined or put aside (decision 0136).
  const [opened, setOpened] = useState<EnrolmentLinkView | null>(null);
  // Home is first in the bar, and what the window opens on (decision 0078).
  const [shell, dispatch] = useShellState([HOME, CHAT, MAIL, DOCS, ISSUES], [HOME]);
  // Whether Home shows every org on this Mac together, remembered between launches.
  const [everyOrg, setEveryOrg] = useState(everyOrgShown);
  const changeEveryOrg = useCallback((on: boolean) => {
    setEveryOrg(on);
    showEveryOrg(on);
  }, []);
  // Something to open once its account is showing: a notification's message, say.
  const [toOpen, setToOpen] = useState<{ readonly account: string; readonly object: string } | null>(null);
  // A Chat conversation a message window asked for, about its mail, in its org.
  const [toDiscuss, setToDiscuss] = useState<Discussing | null>(null);
  // The focused app's commands for the menu bar (decision 0074).
  const [commands, setCommands] = useState<AppCommands | null>(null);
  const [apps, homeApps] = useMemo(() => {
    const chat: ShellApp = { id: CHAT, name: t("chat-app-name"), icon: MessageCircle, color: "teal" };
    const mail: ShellApp = { id: MAIL, name: t("mail-app-name"), icon: Mail, color: "blue" };
    const docs: ShellApp = { id: DOCS, name: t("docs-app-name"), icon: FileText, color: "amber" };
    const issues: ShellApp = { id: ISSUES, name: t("issues-app-name"), icon: Bug, color: "pink" };
    const all: readonly ShellApp[] = [
      { id: HOME, name: t("home-app-name"), icon: House, color: "slate" },
      chat,
      mail,
      docs,
      issues,
      { id: SEARCH, name: t("search-app-name"), icon: Search, color: "violet" },
    ];
    // How Home shows the apps its items open in.
    return [all, { chat, mail, issues, docs }] as const;
  }, [t]);
  // Applied to this window; the choice is made in the Settings window.
  const appearance = useAppearance();
  // Whose shell the page stands in: its own, or on iOS the system's (decision 0126).
  const platform = usePlatform();
  const ios = platform === "ios" ? iosShell() : null;
  // Which page this is: in two columns the detail column has a page of its own (decision 0128),
  // which follows the main page and leaves to it what is the app's as a whole: the menu, the
  // system's notifications, the tabs and the org remembered.
  const role = ios === null ? "main" : PAGE_ROLE;
  const link = ios === null ? null : columnLink();
  const main = role === "main";
  // In the detail column's page, where the main page is: its org, its app and where in it.
  const [following, setFollowing] = useState<Following | null>(null);
  useEffect(() => {
    if (link === null || main) return;
    const stop = link.listen((message) => {
      if (message.kind !== "show") return;
      setWanted(message.account);
      setFollowing({ account: message.account, app: message.app, location: message.location });
    });
    link.post({ kind: "hello" });
    return stop;
  }, [link, main]);
  // iOS's bars take the theme's accent as their tint, and are light or dark as the page is.
  // What the device is called, in what is said of it: the Mac, or as iOS's shell names it.
  const surroundings = useSurroundings(ios);
  useSafeAreas(surroundings);
  const device = ios === null ? "mac" : surroundings?.device === "pad" ? "ipad" : "iphone";
  // Sent only when it differs, though it is worked out on every render.
  const tintJson = JSON.stringify(tintOf(shown(appearance.choice, appearance.system)));
  useEffect(() => {
    const tint = JSON.parse(tintJson) as ShellTint | null;
    if (ios !== null && tint !== null) ios.tint(tint);
  }, [ios, tintJson]);

  const load = useCallback(() => {
    bridge
      .accounts()
      .then(setAccounts)
      .catch((error: unknown) => setNotice(describe(error)));
  }, []);

  useEffect(() => {
    load();
    const stop = bridge.onChange((change) => {
      if (change.kind === "accountRemoved") {
        if (change.reason === "revoked") {
          setNotice(msg("signed-out-by-admin"));
        }
        load();
      } else if (change.kind === "account") {
        load();
      }
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [load]);

  const choose = useCallback((account: string): void => {
    setWanted(account);
    remember(account);
  }, []);

  const current = accounts === null ? null : currentAccount(accounts, wanted);
  const getting = useShownGetting(current?.id ?? null, current?.getting ?? null);

  // The menu bar, described again whenever what it shows changes (decision 0047).
  const orgs = accounts === null ? [] : switcherOrgs(accounts, t);
  const menuInput = {
    apps: shell.tabs.flatMap((id) => apps.filter((app) => app.id === id).map((app) => ({ id: app.id, name: app.name }))),
    columns: shell.columns,
    focused: shell.focused,
    mode: shell.mode,
    orgs: orgs.map((org) => ({ id: org.id, name: org.name })),
    currentOrg: current?.id ?? null,
    commands,
    canGoTo: current !== null,
  };
  // On iOS and iPadOS the page's part of the system's menu bar (decision 0134); on the Mac the
  // whole of it.
  const bar = ios === null ? menuBar(menuInput, t) : mainMenu(menuInput, t);
  // Sent only when it differs, though it is described on every render.
  const latestBar = useRef(bar);
  latestBar.current = bar;
  const barJson = JSON.stringify(bar);
  useEffect(() => {
    if (!main) return;
    const described = latestBar.current;
    if (ios !== null) {
      if ("parts" in described) ios.mainMenu(described);
      return;
    }
    if ("menus" in described) bridge.setMenu(described).catch((error: unknown) => console.error("setting the menu bar", error));
  }, [barJson, main, ios]);

  // Opens the showing org's quick switcher, from the menu bar.
  const goTo = useRef<(() => void) | null>(null);
  // What a chosen item asks, against the state when it is chosen.
  const act = useRef<(action: MenuAction) => void>(() => {});
  act.current = (action) => {
    switch (action.kind) {
      case "settings":
        // On iOS, Settings opens on its list of sections (decision 0137).
        (platform === "ios" ? bridge.openSettings(t("settings-title"), "list") : bridge.openSettings(t("settings-appearance"), "appearance")).catch((e: unknown) =>
          setNotice(describe(e)),
        );
        return;
      case "checkUpdates":
        // The Updates section shows what the check finds; a build that does not update itself
        // says so there.
        bridge
          .openSettings(t("settings-updates"), "updates")
          .then(() => bridge.updates())
          .then((updates) => (updates.available ? bridge.checkForUpdates() : undefined))
          .catch((e: unknown) => setNotice(describe(e)));
        return;
      case "goTo":
        goTo.current?.();
        return;
      case "addOrg":
        if (current !== null) {
          setAdding(true);
        }
        return;
      case "org":
        choose(action.id);
        return;
      case "close":
        if (shell.focused === null) {
          bridge.closeWindow().catch((e: unknown) => setNotice(describe(e)));
        } else {
          dispatch({ type: "close", app: shell.focused });
        }
        return;
      case "mode":
        dispatch({ type: "mode", mode: action.mode });
        return;
      case "app":
        dispatch({ type: "focus", app: action.id });
        return;
      case "step": {
        // On iOS the apps are the tab bar's, and the step goes round them (decision 0134).
        const order = ios === null ? shell.columns : menuInput.apps.map((app) => app.id);
        const next = stepApp(order, shell.focused, action.by);
        if (next !== null) {
          dispatch({ type: "focus", app: next });
        }
        return;
      }
      case "command": {
        const all = [...(commands?.file ?? []), ...(commands?.menu?.items ?? [])];
        const chosen = all.find((c) => c?.id === action.id);
        if (chosen?.enabled === true) chosen.run();
        return;
      }
    }
  };
  // What a message window hands the main window: a link to open, or mail to discuss in Chat,
  // in the message's org.
  useEffect(() => {
    if (!main) return;
    const stop = bridge.onMailWindow(({ message }) => {
      if (message.kind === "open") {
        choose(message.account);
        setToOpen({ account: message.account, object: message.object });
      } else if (message.kind === "discuss") {
        choose(message.account);
        setToDiscuss({ account: message.account, people: message.people, body: message.body });
      }
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [choose, main]);
  useEffect(() => {
    const stop = bridge.onMenu(({ id, window }) => {
      const action = menuAction(id);
      // A message window in front acts on Mail's commands itself.
      if (action?.kind === "command" && isMessageWindow(window)) return;
      if (action !== null) {
        act.current(action);
      }
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  // On iOS the system's menu bar tells the main page what was chosen (decision 0134).
  useEffect(() => {
    if (ios === null || !main) return;
    return ios.onCommand((id) => {
      const action = menuAction(id);
      if (action !== null) act.current(action);
    });
  }, [ios, main]);

  // A link opened from outside: as the app starts, the link waits for the page to take it.
  useEffect(() => {
    if (!main) return;
    const take = (): void => {
      bridge
        .openedLink()
        .then((taken) => {
          if (taken !== null) setOpened(taken);
        })
        .catch((error: unknown) => console.error("taking an opened link", error));
    };
    take();
    const stop = bridge.onEnrolmentLink(take);
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [main]);
  // With an org already here, the link's org is added beside it.
  const hasOrg = current !== null;
  useEffect(() => {
    if (opened !== null && hasOrg) setAdding(true);
  }, [opened, hasOrg]);

  if (accounts === null || platform === null) {
    return <main className="app-loading" aria-busy="true" />;
  }

  const joined = (account: AccountView): void => {
    setOpened(null);
    choose(account.id);
    load();
  };

  // On an iPhone or iPad the first screen is Join, which scans a code with the camera (decision
  // 0136); a link opened from outside starts at its org, on the Mac too.
  if (current === null && (device !== "mac" || opened !== null)) {
    return (
      <main className="join-screen">
        {notice !== null && <Banner tone="info" title={t(notice)} onDismiss={() => setNotice(null)} />}
        <Join key={opened === null ? "" : `${opened.address} ${opened.code}`} device={device} link={opened} onEnrolled={joined} onCancel={opened === null ? undefined : () => setOpened(null)} />
      </main>
    );
  }

  if (current === null) {
    return (
      <main className="first-run">
        <section className="first-run-tile" aria-labelledby="first-run-title">
          <h1 id="first-run-title">{t("first-run-title")}</h1>
          {notice !== null && <Banner tone="info" title={t(notice)} onDismiss={() => setNotice(null)} />}
          <Enrol onEnrolled={joined} />
        </section>
      </main>
    );
  }

  return (
    <>
      <Workspace
        key={current.id}
        account={current}
        accounts={accounts}
        everyOrg={everyOrg}
        onEveryOrg={changeEveryOrg}
        onOpenIn={(account, object) => {
          // Another org's item: that org shows, and its workspace opens the item.
          choose(account);
          setToOpen({ account, object });
        }}
        apps={apps}
        homeApps={homeApps}
        state={shell}
        onAction={dispatch}
        onError={setNotice}
        toOpen={toOpen?.account === current.id ? toOpen.object : null}
        onOpened={() => setToOpen(null)}
        toDiscuss={toDiscuss?.account === current.id ? toDiscuss : null}
        onDiscussed={() => setToDiscuss(null)}
        onCommands={setCommands}
        goTo={goTo}
        ios={ios}
        columns={surroundings?.columns === 2 ? 2 : 1}
        role={role}
        link={link}
        following={following?.account === current.id ? following : null}
        device={device}
        narrowBar={surroundings?.horizontal === "compact"}
        switcher={{
          person: current.userName,
          orgs: switcherOrgs(accounts, t),
          current: current.id,
          onSwitch: choose,
          onAdd: () => setAdding(true),
          onRemove: (id) => setRemoving(accounts.find((a) => a.id === id) ?? null),
          // iOS has no menu bar to hold Settings: it is opened from the person's orgs, as a
          // sheet (decisions 0120 and 0129).
          ...(ios !== null ? { onSettings: () => act.current({ kind: "settings" }) } : {}),
          ...(current.connection.kind === "offline"
            ? { onReconnect: () => void bridge.reconnect(current.id).catch((e: unknown) => setNotice(describe(e))) }
            : {}),
        }}
        notices={
          (getting !== null || notice !== null) && (
            <>
              {getting !== null && <OrgProgress org={orgName(current)} received={getting.received} total={getting.total} />}
              {notice !== null && <Banner tone="info" title={t(notice)} onDismiss={() => setNotice(null)} />}
            </>
          )
        }
      />

      {main && (
        <OsNotifications
          accounts={accounts}
          onOpen={(account, object) => {
            choose(account);
            if (object !== null) {
              // The workspace opens it in the app that shows it.
              setToOpen({ account, object });
            }
          }}
        />
      )}

      <Sheet
        title={t("add-org-title")}
        isOpen={adding}
        onOpenChange={(open) => {
          setAdding(open);
          if (!open) setOpened(null);
        }}
        isDismissable={false}
      >
        {(close) =>
          device !== "mac" || opened !== null ? (
            <Join
              key={opened === null ? "" : `${opened.address} ${opened.code}`}
              device={device}
              link={opened}
              onCancel={() => {
                setOpened(null);
                close();
              }}
              onEnrolled={(account) => {
                close();
                joined(account);
              }}
            />
          ) : (
            <Enrol
              onCancel={close}
              onEnrolled={(account) => {
                close();
                joined(account);
              }}
            />
          )
        }
      </Sheet>

      <Dialog
        title={t("remove-title", { org: orgName(removing ?? current), device })}
        isOpen={removing !== null}
        onOpenChange={(open) => {
          if (!open) setRemoving(null);
        }}
        actions={(close) => (
          <>
            <Button variant="secondary" onPress={close}>
              {t("remove-cancel")}
            </Button>
            <Button
              variant="danger"
              onPress={() => {
                const account = removing;
                close();
                if (account !== null) {
                  bridge
                    .removeAccount(account.id)
                    .then(load)
                    .catch((e: unknown) => setNotice(describe(e)));
                }
              }}
            >
              {t("remove-confirm")}
            </Button>
          </>
        )}
      >
        {t("remove-body", { device })}
      </Dialog>
    </>
  );
}

/** What is unread in each app, for iOS's tab bar: what Home lists for Chat and for Mail. */
export function unreadCounts(overview: Pick<HomeOverview, "unread" | "waitingOnMe">): Record<string, number> {
  return { [CHAT]: overview.unread.length, [MAIL]: overview.waitingOnMe.length };
}

/** Where the main page is, as the detail column's page follows it (decision 0128). */
interface Following {
  readonly account: string;
  readonly app: string;
  readonly location: string;
}

/** A Chat conversation to start about mail: with these people, its composer holding `body`. */
interface Discussing {
  readonly account: string;
  readonly people: readonly string[];
  readonly body: JsonValue;
}

interface WorkspaceProps {
  readonly account: AccountView;
  /** Every org on this Mac, for Home. */
  readonly accounts: readonly AccountView[];
  readonly everyOrg: boolean;
  readonly onEveryOrg: (on: boolean) => void;
  /** Shows another org, and opens an object there. */
  readonly onOpenIn: (account: string, object: string) => void;
  /** How Home shows the apps its items open in. */
  readonly homeApps: { readonly chat: ShellApp; readonly mail: ShellApp; readonly issues: ShellApp; readonly docs: ShellApp };
  readonly apps: readonly ShellApp[];
  readonly state: ShellState;
  readonly onAction: (action: ShellAction) => void;
  readonly onError: (message: Message) => void;
  readonly switcher: ShellProps["switcher"];
  readonly notices: ReactNode;
  /** An object to open, from a notification, in the app that shows it. */
  readonly toOpen: string | null;
  readonly onOpened: () => void;
  /** A Chat conversation to start, from a message window. */
  readonly toDiscuss: Discussing | null;
  readonly onDiscussed: () => void;
  /** Tells the menu bar the focused app's commands, whenever what it shows of them changes. */
  readonly onCommands: (commands: AppCommands | null) => void;
  /** Set to what opens the quick switcher, for the menu bar's Go To… (⌘K). */
  readonly goTo: { current: (() => void) | null };
  /** On iOS and iPadOS, the system's shell, which the page's stands inside (decision 0126). */
  readonly ios: IosChrome | null;
  /** How many columns the room allows (decision 0128). */
  readonly columns: 1 | 2;
  /** Which page this is: the main one, or the detail column's. */
  readonly role: "main" | "detail";
  /** On iOS, the way to the other page of two columns. */
  readonly link: ColumnLink | null;
  /** In the detail column's page, where the main page is in this org. */
  readonly following: Following | null;

  /** What the device is called. */
  readonly device: Device;
  /** On iOS, whether the system's bar is narrow, as on the iPhone: the page puts less in it. */
  readonly narrowBar: boolean;
}

/** The shell for one account, with its apps. Keyed by the account, so each starts afresh. */
function Workspace({ account, accounts, everyOrg, onEveryOrg, onOpenIn, homeApps, apps, state, onAction, onError, switcher, notices, toOpen, onOpened, toDiscuss, onDiscussed, onCommands, goTo, ios, columns, role, link, following, device, narrowBar }: WorkspaceProps): ReactNode {
  const detailPage = role === "detail";
  const chatOpener = useRef<ChatOpener | null>(null);
  const mailOpener = useRef<MailOpener | null>(null);
  const issuesOpener = useRef<IssuesOpener | null>(null);
  const docsOpener = useRef<DocsOpener | null>(null);
  const searchOpener = useRef<SearchOpener | null>(null);
  // On iOS an attached file opens in Docs' viewer, over the app it is in (decision 0151).
  const failViewing = useCallback((error: unknown) => onError(describe(error)), [onError]);
  const viewing = useViewing(account.id, ios !== null, failViewing);
  // Opens an object in the app that shows it: mail and mailboxes in Mail; issues, their comments,
  // lists and milestones in Issues; documents, folders and their files in Docs; any other file
  // in the Mac's app for it; the rest in Chat. One the device does not hold, such as an old
  // search result, is read back to first.
  //
  // On iOS a result opened from Search that is one thing to read, as a message, a mail, an issue,
  // a document or a file, is pushed over Search's results, in the app that shows it (Aaron,
  // 2026-12-03); a place, as a mailbox, a folder or a list, opens in its app's tab, to browse.
  const [lent, setLent] = useState<string | null>(null);
  const route = useCallback(
    (object: string, fromSearch = false): void => {
      // The detail column's page opens nothing itself: the main page shows it where it is shown.
      if (detailPage) {
        link?.post({ kind: "open", account: account.id, object, fromSearch });
        return;
      }
      const bring = (app: string, one: boolean): void => {
        if (fromSearch && one) {
          setLent(app);
        } else {
          onAction({ type: "open", app });
        }
      };
      void (async () => {
        let found = await bridge.object(account.id, object);
        if (found === null) {
          if (account.connection.kind !== "live" && account.connection.kind !== "catchingUp") {
            onError(msg("search-app-open-offline"));
            return;
          }
          found = (await bridge.reveal(account.id, object)) ? await bridge.object(account.id, object) : null;
          if (found === null) {
            onError(msg("search-app-open-gone"));
            return;
          }
        }
        if (found.typeName === ISSUE || found.typeName === ISSUE_COMMENT || found.typeName === ISSUE_LIST || found.typeName === MILESTONE) {
          bring(ISSUES, found.typeName === ISSUE || found.typeName === ISSUE_COMMENT);
          // A milestone shows in its list.
          const [shown, typeName] = found.typeName === MILESTONE ? [found.parent ?? object, ISSUE_LIST] : [object, found.typeName];
          issuesOpener.current?.open(shown, typeName, found.parent);
          return;
        }
        // Documents, folders, and files in Docs' places open in Docs; other files in their app.
        const inDocs = found.typeName === FILE ? found.parent !== null && DOCS_PLACES.has((await bridge.object(account.id, found.parent))?.typeName ?? "") : DOCS_TYPES.has(found.typeName);
        if (inDocs) {
          bring(DOCS, found.typeName === DOCUMENT || found.typeName === FILE);
          docsOpener.current?.open(object, found.typeName, found.parent);
          return;
        }
        if (found.typeName === FILE) {
          // On iOS a file opens in Docs' viewer over what it is attached to, which has the
          // screen to push it on: the message or mail is opened, to tap it there (decision 0151).
          if (ios !== null && found.parent !== null) {
            route(found.parent, fromSearch);
            return;
          }
          await bridge.openAttachment(account.id, object);
          return;
        }
        const mail = found.typeName === MAIL_ITEM || found.typeName === MAILBOX;
        const opener = mail ? mailOpener.current : chatOpener.current;
        bring(mail ? MAIL : CHAT, found.typeName !== MAILBOX);
        opener?.open(object);
      })().catch((error: unknown) => onError(describe(error)));
    },
    [account.id, account.connection.kind, onAction, onError, detailPage, link, ios],
  );
  // Starts a conversation in Chat about mail or an issue; the detail column's page asks the
  // main page to.
  const discuss = useCallback(
    (people: readonly string[], body: JsonValue): void => {
      if (detailPage) {
        link?.post({ kind: "discuss", account: account.id, people, body });
        return;
      }
      onAction({ type: "open", app: CHAT });
      chatOpener.current?.discuss(people, body);
    },
    [account.id, detailPage, link, onAction],
  );
  const chat = viewing.over(CHAT, useChatApp({ account, onError, onLink: route, onViewFile: viewing.view(CHAT) }, chatOpener));
  const front = useFrontMessage();
  const mail = viewing.over(
    MAIL,
    useMailApp(
      {
        account,
        front,
        onError,
        onLink: route,
        onDiscuss: discuss,
        onViewFile: viewing.view(MAIL),
      },
      mailOpener,
    ),
  );
  const issues = viewing.over(
    ISSUES,
    useIssuesApp(
      {
        account,
        onError,
        onLink: route,
        onDiscuss: discuss,
        onViewFile: viewing.view(ISSUES),
      },
      issuesOpener,
    ),
  );
  const docs = useDocsApp({ account, onError, onLink: route, narrowBar }, docsOpener);
  // Opens what Search or the switcher found where it is shown. A space narrows a search to what
  // is in it; a file shows in Docs, or opens in the Mac's app for it if Docs does not hold it.
  const show = useCallback(
    (object: string, typeName: string): void => {
      if (typeName === SPACE) {
        onAction({ type: "open", app: SEARCH });
        setLent(null);
        searchOpener.current?.search({ ...emptyQuery(), within: object, order: "newest" });
      } else {
        route(object);
      }
    },
    [onAction, route],
  );
  // A result opened in Search on iOS is pushed over its results.
  const showResult = useCallback(
    (object: string, typeName: string): void => {
      if (typeName === SPACE) show(object, typeName);
      else route(object, true);
    },
    [show, route],
  );
  const searchApp = useSearchApp({ account, onError, onOpen: ios === null ? show : showResult, stack: ios === null ? null : { beside: columns === 2 } }, searchOpener);
  const lenders: Readonly<Record<string, AppView>> = { [CHAT]: chat, [MAIL]: mail, [ISSUES]: issues, [DOCS]: docs };
  const search: AppView = searchApp.levels === undefined ? searchApp : { ...searchApp, levels: resultOver(searchApp.levels, lent, (app) => lenders[app]?.levels, setLent) };
  const home = useHomeApp({
    account,
    accounts,
    everyOrg,
    onEveryOrg,
    apps: homeApps,
    onOpen: ({ account: where, object }: Opening) => {
      if (where === account.id) route(object);
      else onOpenIn(where, object);
    },
  });
  const ask = useQuickSwitcher({
    account,
    onError,
    onShow: show,
    onTalkTo: (person) => {
      onAction({ type: "open", app: CHAT });
      chatOpener.current?.talkTo(person);
    },
    onSearch: (query) => {
      onAction({ type: "open", app: SEARCH });
      setLent(null);
      searchOpener.current?.search(query);
    },
    onSaved: (saved) => {
      onAction({ type: "open", app: SEARCH });
      setLent(null);
      searchOpener.current?.saved(saved);
    },
    // The system draws Go To on iOS's main page (decision 0135).
    system: ios !== null && !detailPage ? ios : null,
  });

  goTo.current = ask.onAsk;
  useEffect(() => () => {
    goTo.current = null;
  }, [goTo]);  // The focused app's commands. What the menu shows of them is sent when it changes; choosing
  // one runs the app's latest, so it acts on what the app shows then.
  // While a message window is in front, the menu shows Mail's, which act on its conversation.
  const focusedCommands = front !== null || state.focused === MAIL ? mail.commands : state.focused === CHAT ? chat.commands : state.focused === ISSUES ? issues.commands : state.focused === DOCS ? docs.commands : null;
  const latestCommands = useRef(focusedCommands);
  latestCommands.current = focusedCommands;
  const shown = focusedCommands === null ? null : JSON.stringify(focusedCommands, (key, value: unknown) => (key === "run" ? undefined : value));
  useEffect(() => {
    const commands = latestCommands.current;
    if (commands === null) {
      onCommands(null);
      return;
    }
    const latest = (c: AppCommand): AppCommand => ({
      ...c,
      run: () => {
        const now = latestCommands.current;
        [...(now?.file ?? []), ...(now?.menu?.items ?? [])].find((x) => x?.id === c.id)?.run();
      },
    });
    onCommands({
      file: commands.file.map(latest),
      menu: commands.menu === null ? null : { label: commands.menu.label, items: commands.menu.items.map((c) => (c === null ? null : latest(c))) },
    });
  }, [shown, onCommands]);
  useEffect(() => () => onCommands(null), [onCommands]);
  const fullScreen = useFullScreen();
  // What iOS's tab bar counts on each tab: conversations with something unread, and mail
  // waiting on the person, as Home lists them.
  const overview = useLive(account.id, ios === null || detailPage ? null : { kind: "home" });
  const counts = useMemo(() => (overview.state === "ready" ? unreadCounts(overview.value) : {}), [overview]);
  const system = useMemo(() => (ios === null ? null : { chrome: ios, counts, columns, role }), [ios, counts, columns, role]);

  // Two columns' pages keep to one place (decision 0128). The main page says where the app in
  // front is; the detail page goes there, and says where the person takes it in turn.
  const views: Readonly<Record<string, AppView>> = { [HOME]: home, [CHAT]: chat, [MAIL]: mail, [ISSUES]: issues, [DOCS]: docs, [SEARCH]: search };
  const focused = detailPage ? (following?.app ?? null) : state.focused;
  const levels = focused === null ? undefined : views[focused]?.levels;
  const location = levels?.location ?? null;
  const go = useRef(levels?.go);
  go.current = levels?.go;
  // Where this page last knew the other to be, so that neither tells the other where it is.
  const known = useRef<string | null>(null);
  const routeRef = useRef(route);
  routeRef.current = route;
  const discussRef = useRef(discuss);
  discussRef.current = discuss;
  const latest = useRef({ focused, location });
  latest.current = { focused, location };
  // The main page: tells where it is, when that changes or the detail page asks.
  useEffect(() => {
    if (link === null || detailPage) return;
    const tell = (): void => {
      const { focused: app, location: where } = latest.current;
      if (app === null || where === null) return;
      known.current = where;
      link.post({ kind: "show", account: account.id, app, location: where });
    };
    const stop = link.listen((message) => {
      if (message.kind === "hello") {
        tell();
        return;
      }
      if (message.account !== account.id) return;
      if (message.kind === "follow" && message.app === latest.current.focused && message.location !== latest.current.location) {
        known.current = message.location;
        go.current?.(message.location);
      } else if (message.kind === "open") {
        routeRef.current(message.object, message.fromSearch);
      } else if (message.kind === "discuss") {
        discussRef.current(message.people, message.body);
      }
    });
    tell();
    return stop;
  }, [link, detailPage, account.id]);
  useEffect(() => {
    if (link === null || detailPage || columns !== 2 || focused === null || location === null || location === known.current) return;
    known.current = location;
    link.post({ kind: "show", account: account.id, app: focused, location });
  }, [link, detailPage, columns, account.id, focused, location]);
  // The detail page: goes where the main page is, and tells it where the person goes.
  useEffect(() => {
    if (!detailPage || following === null) return;
    if (state.focused !== following.app) onAction({ type: "focus", app: following.app });
  }, [detailPage, following, state.focused, onAction]);
  useEffect(() => {
    if (!detailPage || following === null || state.focused !== following.app) return;
    known.current = following.location;
    go.current?.(following.location);
  }, [detailPage, following, state.focused]);
  // Where the detail page was when it last looked: only a change is the person's doing. Sent
  // somewhere, it is still where it was until it has drawn again, and that is no move to tell.
  const was = useRef(location);
  useEffect(() => {
    const moved = location !== was.current;
    was.current = location;
    if (!moved || !detailPage || link === null || following === null || focused === null || location === null || location === known.current) return;
    if (state.focused !== following.app) return;
    known.current = location;
    link.post({ kind: "follow", account: account.id, app: focused, location });
  }, [detailPage, link, following, focused, location, state.focused, account.id]);

  useEffect(() => {
    if (toOpen !== null) {
      route(toOpen);
      onOpened();
    }
  }, [toOpen, onOpened, route]);
  useEffect(() => {
    if (toDiscuss !== null) {
      onAction({ type: "open", app: CHAT });
      chatOpener.current?.discuss(toDiscuss.people, toDiscuss.body);
      onDiscussed();
    }
  }, [toDiscuss, onDiscussed, onAction]);
  const workspace = (
    <Shell
      apps={apps}
      state={state}
      onAction={onAction}
      device={device}
      {...(system === null ? {} : { system })}
      onAsk={ask.onAsk}
      askPanel={ask.panel}
      renderApp={(app) => (app.id === HOME ? home : app.id === CHAT ? chat : app.id === MAIL ? mail : app.id === ISSUES ? issues : app.id === DOCS ? docs : search)}
      switcher={switcher}
      notices={notices}
      windowControls={!fullScreen}
    />
  );
  // Under iOS's shell a long press opens the system's own menu (decision 0133), and a touch on a
  // row that swipes holds the system's swipe back (decision 0146), and a shake undoes in the
  // editor shown (decision 0149).
  return ios === null ? (
    workspace
  ) : (
    <PressMenuProvider system={ios.press}>
      <RowSwipeProvider system={ios.swipe}>
        <UndoSystemProvider system={ios.undo}>{workspace}</UndoSystemProvider>
      </RowSwipeProvider>
    </PressMenuProvider>
  );
}
