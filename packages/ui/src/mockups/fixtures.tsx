/**
 * What Phase 2's mockups share (decision 0093): the whole window from the real shell, with the
 * apps of Phase 2, and customers from outside the org beside Chat's people. Stories only.
 */

import type { Decorator } from "@storybook/react-vite";
import { Bug, FileText, House, Mail, MessageCircle, ShieldCheck } from "lucide-react";
import { useState, type ReactNode } from "react";
import { fn } from "storybook/test";

import { ChatEnvironmentProvider, personColor, type ChatEnvironment } from "../chat/environment.tsx";
import { environment, JONAS, LENA, MAYA, people, PRIYA, SAM } from "../chat/fixtures.tsx";
import { SUPPORT } from "../mail/fixtures.tsx";
import type { DocsFolder, DocsItem } from "../docs/types.ts";
import banner from "./story-images/banner.svg?url";
import boardShot from "./story-images/board-screenshot.svg?url";
import checklist from "./story-images/checklist-sheet.svg?url";
import latencyPage from "./story-images/latency-page.svg?url";
import notesPage1 from "./story-images/notes-page-1.svg?url";
import notesPage2 from "./story-images/notes-page-2.svg?url";
import planPage from "./story-images/plan-page.svg?url";
import kickoff from "./story-images/roadmap-slide.svg?url";
import walkthrough from "./story-images/walkthrough-frame.svg?url";
import type { Recipient } from "../mail/types.ts";
import { sampleSwitcher } from "../shell/fixtures.tsx";
import { Shell, useShellState, type AppView } from "../shell/Shell.tsx";
import type { PhonePanes } from "../shell/Stack.tsx";
import type { Device, ShellApp } from "../shell/types.ts";

export const DANA = "0196a1e0-6000-7000-8000-000000000001";
export const MARCO = "0196a1e0-6000-7000-8000-000000000002";
export const INES = "0196a1e0-6000-7000-8000-000000000003";
export const TOM = "0196a1e0-6000-7000-8000-000000000004";

/** Customers, from outside the org. */
export const customers = [
  { id: DANA, name: "Dana Whitfield", address: "dana@northwind.example" },
  { id: MARCO, name: "Marco Ruiz", address: "marco@kestrel.example" },
  { id: INES, name: "Ines Okafor", address: "ines@okafor.example" },
  { id: TOM, name: "Tom Becker", address: "tom@fernwood.example" },
];

/** Senders the gateway held back, known by their addresses alone. */
export const strangers = [
  { id: "billing@hetzner-invoices.example", name: "Hetzner Billing" },
  { id: "accounts@fernwood-supply.example", name: "Accounts" },
  { id: "hello@growthtips.example", name: "Growth Tips" },
];

/** Chat's people, with the customers and strangers marked as outside. */
const withCustomers: ChatEnvironment = {
  ...environment,
  person: (id) => {
    const customer = customers.find((c) => c.id === id) ?? strangers.find((c) => c.id === id);
    if (customer !== undefined) return { name: customer.name, color: personColor(id), outside: true };
    return { name: people.find((p) => p.id === id)?.name ?? (id === SUPPORT ? "support@" : "Someone"), color: personColor(id) };
  },
};

export const withPeople: Decorator = (Story) => (
  <ChatEnvironmentProvider value={withCustomers}>
    <Story />
  </ChatEnvironmentProvider>
);

/** Who mail can go to: Chat's people, then the customers. */
export const recipients: readonly Recipient[] = [
  ...people.map((p) => ({ id: p.id, name: p.name, kind: "person" as const })),
  ...customers.map((c) => ({ id: c.id, name: c.name, kind: "person" as const, outside: true })),
];

/** Today at `hour`:`minute`, `days` from today, at Chat's fixed time. */
export function at(hour: number, minute: number, days = 0): string {
  return new Date(2026, 10, 18 + days, hour, minute).toISOString();
}

/** Phase 2's apps, as the bar shows them. */
export const apps: readonly ShellApp[] = [
  { id: "home", name: "Home", icon: House, color: "slate" },
  { id: "chat", name: "Chat", icon: MessageCircle, color: "teal" },
  { id: "mail", name: "Mail", icon: Mail, color: "blue" },
  { id: "docs", name: "Docs", icon: FileText, color: "violet" },
  { id: "issues", name: "Issues", icon: Bug, color: "pink" },
];

/** The admin console, which the bar shows only to Owners, Admins and Auditors (spec 10.1). */
export const adminApp: ShellApp = { id: "admin", name: "Admin", icon: ShieldCheck, color: "amber" };

/** What is unread in the mockups' apps, as the system's tab bar counts it. */
export const unread: Readonly<Record<string, number>> = { chat: 5, mail: 2 };

/**
 * The window, in Focus with one app open, showing `view` for it: the Mac's, or an iPhone's or
 * iPad's screen (Phase 3's mockups, decision 0120). `device` is the layout the story is drawn
 * for. `platform` is what the device is, when its window's size gives it the other's layout: an
 * iPad in half its screen lays out as an iPhone, and the iPhone Duo open and sideways as an iPad
 * with two panes (decision 0123). The shell works the layout out from the size itself.
 */
export function MockWindow({
  open,
  view,
  device = "mac",
  platform = device,
  admin = false,
}: {
  readonly open: string;
  readonly view: AppView;
  readonly device?: Device;
  readonly platform?: Device;
  /** Whether the person may open the admin console, which the bar then shows. */
  readonly admin?: boolean;
}): ReactNode {
  const shown = admin ? [...apps, adminApp] : apps;
  const [shell, dispatch] = useShellState(
    shown.map((a) => a.id),
    // The iPhone's bar shows the apps that are open, so there they all are, as in `iphone-chat.png`.
    device === "iphone" ? [...shown.map((a) => a.id), open] : [open],
    "focus",
  );
  return (
    <Shell
      apps={shown}
      state={shell}
      onAction={dispatch}
      switcher={{ ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() }}
      device={platform}
      onAsk={fn()}
      renderApp={(app) => (app.id === open ? view : { title: app.name, content: null })}
    />
  );
}

/** Docs' spaces, folders and items: the browser shows them, and the editor's navigator lists Releases' items beside the open plan. */
export const spaces: readonly DocsFolder[] = [
  {
    id: "platform",
    name: "Platform",
    kind: "space",
    children: [
      { id: "design", name: "Design notes", kind: "folder", children: [] },
      { id: "releases", name: "Releases", kind: "folder", children: [{ id: "archive", name: "0.2 archive", kind: "folder", children: [] }] },
      { id: "runbooks", name: "Runbooks", kind: "folder", children: [] },
    ],
  },
  { id: "website", name: "Website", kind: "space", children: [] },
  { id: "company", name: "Company", kind: "space", children: [] },
  { id: "clients", name: "Clients", kind: "space", children: [] },
];

const platform = { kind: "space", name: "Platform" } as const;

function item(fields: Partial<DocsItem> & Pick<DocsItem, "id" | "name" | "kind" | "owner" | "modified">): DocsItem {
  return { mediaType: null, size: null, items: null, created: at(10, 0, -35), access: platform, editing: null, checkOut: null, preview: null, ...fields };
}

export const BANNER_DESIGN = "release-0.3-banner.afdesign";

const WORD = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

export const items: readonly DocsItem[] = [
  item({ id: "archive", name: "0.2 archive", kind: "folder", owner: JONAS, modified: at(16, 0, -19), items: 14 }),
  item({ id: "plan", name: "Release 0.3 plan", kind: "doc", owner: MAYA, modified: at(14, 4), editing: MAYA, starred: true, preview: planPage }),
  item({ id: "changelog", name: "Release 0.3 changelog draft", kind: "doc", owner: JONAS, modified: at(11, 20), preview: planPage }),
  item({ id: "notes", name: "Release notes for customers.docx", kind: "file", mediaType: WORD, size: 86_000, owner: LENA, modified: at(10, 5), preview: notesPage1 }),
  item({ id: "banner", name: BANNER_DESIGN, kind: "file", mediaType: "application/x-affinity-designer", size: 48_200_000, owner: PRIYA, modified: at(13, 58), checkOut: { by: SAM, at: at(10, 40) }, preview: banner }),
  item({ id: "bannerpng", name: "release-0.3-banner.png", kind: "file", mediaType: "image/png", size: 820_000, owner: PRIYA, modified: at(14, 0), preview: banner }),
  item({ id: "board", name: "Issues board.png", kind: "file", mediaType: "image/png", size: 412_000, owner: MAYA, modified: at(16, 20, -1), preview: boardShot }),
  item({ id: "video", name: "release-0.3-walkthrough.mov", kind: "file", mediaType: "video/quicktime", size: 412_000_000, owner: PRIYA, modified: at(17, 30, -1), checkOut: { by: PRIYA, at: at(9, 15) }, preview: walkthrough }),
  item({ id: "kickoff", name: "Release 0.3 kickoff.pptx", kind: "file", mediaType: "application/vnd.openxmlformats-officedocument.presentationml.presentation", size: 5_600_000, owner: SAM, modified: at(9, 30, -14), preview: kickoff }),
  item({ id: "latency", name: "sync-latency-oct.pdf", kind: "file", mediaType: "application/pdf", size: 1_200_000, owner: PRIYA, modified: at(15, 0, -21), preview: latencyPage }),
  item({ id: "checklist", name: "rc-checklist.xlsx", kind: "file", mediaType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", size: 48_000, owner: LENA, modified: at(12, 0, -23), preview: checklist }),
  item({ id: "sync", name: "Sync protocol v2", kind: "doc", owner: SAM, modified: at(9, 0, -27), access: { kind: "restricted" }, preview: planPage }),
];

/** The Word document's pages, as the viewer shows them. */
export const notesPages: readonly string[] = [notesPage1, notesPage2];

/** Platform's folders, as the first of the browser's columns. */
export const platformFolders: readonly DocsItem[] = [
  item({ id: "design", name: "Design notes", kind: "folder", owner: MAYA, modified: at(11, 0, -3), items: 9 }),
  item({ id: "releases", name: "Releases", kind: "folder", owner: SAM, modified: at(14, 4), items: items.length }),
  item({ id: "runbooks", name: "Runbooks", kind: "folder", owner: JONAS, modified: at(10, 0, -12), items: 6 }),
];

/** The spaces with Releases' documents and files in the tree, as beside an open document. */
export const spacesWithItems: readonly DocsFolder[] = spaces.map(function withItems(folder: DocsFolder): DocsFolder {
  return {
    ...folder,
    children: folder.children.map(withItems),
    ...(folder.id === "releases" ? { items: items.flatMap((i) => (i.kind === "folder" ? [] : [{ id: i.id, name: i.name, kind: i.kind, mediaType: i.mediaType }])) } : {}),
  };
});

/** Which of an app's three screens the iPhone starts on. */
export type PhoneScreen = "places" | "list" | "chosen";

/**
 * An app's three panes on the iPhone, for a mockup: which screen is up, and the ways between
 * them. On the Mac and iPad, where all three show, something is always chosen.
 */
/** A story's parameters for one size: a size class, or one of the named sizes (screenshots.ts). */
export function sized(size: string): { readonly sizeClasses: readonly string[]; readonly playSize: string; readonly everyMode: false } {
  return { sizeClasses: [size], playSize: size, everyMode: false };
}

/** The layout the shell gave the window in a story: "iphone", "ipad" or "mac". */
export function layoutOf(canvas: HTMLElement): string | null {
  return canvas.querySelector(".cl-shell")?.getAttribute("data-device") ?? null;
}

export function usePhoneScreens(device: Device, start: PhoneScreen, app: string, place: string, titled: Pick<PhonePanes, "ownBack" | "placesTitled" | "listTitled"> = {}) {
  const [screen, setScreen] = useState<PhoneScreen>(start);
  const phone: PhonePanes = { app, place, browsing: screen === "places", onPlaces: () => setScreen("places"), onList: () => setScreen("list"), ...titled };
  return {
    phone,
    onPhone: device === "iphone",
    reading: device === "iphone" ? screen === "chosen" : true,
    toList: () => setScreen("list"),
    toChosen: () => setScreen("chosen"),
  };
}
