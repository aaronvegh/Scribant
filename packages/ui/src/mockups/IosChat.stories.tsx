/**
 * Chat on iOS, as the touch idiom draws it (decision 0132): the first of the mockups redrawn
 * for iOS's own shell (decisions 0126 to 0129), for Aaron to approve before the other apps
 * follow. The page is the real shell inside the system's, with Chat's real parts in their touch
 * forms; the bars round it are a stand-in for the system's, drawn from what the shell tells the
 * system (`system-frame/fixtures.tsx`). Invented people and messages, at Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { photo, storyUrl } from "../attachments/fixtures.ts";
import { ChatComposer } from "../chat/ChatComposer.tsx";
import { ConversationPane } from "../chat/ChatLayout.tsx";
import { ConversationNav } from "../chat/ConversationNav.tsx";
import { ChatEnvironmentProvider } from "../chat/environment.tsx";
import { at as when, conversation, environment, everything, handlers, JONAS, list, MAYA, message, people, SAM, text } from "../chat/fixtures.tsx";
import { MessageList } from "../chat/MessageList.tsx";
import { MessageRow } from "../chat/MessageRow.tsx";
import { ThreadPane } from "../chat/ThreadPane.tsx";
import { FileViewer } from "../docs/Files.tsx";
import { renderSampleApp, sampleSwitcher } from "../shell/fixtures.tsx";
import { Shell, useShellState, type AppLevel, type AppView } from "../shell/Shell.tsx";
import type { SystemChrome } from "../shell/system.ts";
import type { Device, ShellApp } from "../shell/types.ts";
import { SystemContextMenu, SystemFrame, useStandIn, type FrameArrangement, type FrameBars } from "../system-frame/fixtures.tsx";
import { apps, unread, withPeople } from "./fixtures.tsx";

const on = handlers();
const root = conversation[1];
const pinned = apps.map((app) => app.id);

type Place = "list" | "conversation" | "thread" | "file";

const replies = [
  message({ author: SAM, createdAt: when(9, 14), body: text("Looking now.") }),
  message({ author: MAYA, createdAt: when(9, 26), body: text("If this merges by Friday I'll keep the Monday freeze.") }),
];

/** A photo sent to the conversation, which opens in Docs' viewer (decision 0151). */
const withPhoto = [...conversation, message({ author: MAYA, createdAt: when(9, 32), body: text("The view from the offsite."), attachments: [photo] })];

interface ScreenProps {
  readonly bars: FrameBars;
  /** One column, or the list beside or over what is chosen (decisions 0128 and 0131). */
  readonly arrangement?: FrameArrangement;
  readonly at: Place;
  /** Over what is chosen, the list out over it, as by the sidebar button. */
  readonly listOut?: boolean;
  /** What the device is, as iOS's shell names it: the iPad, or an iPhone (the Duo is one). */
  readonly device?: Device;
  /** A long press on a message: the system's context menu, with its actions. */
  readonly pressed?: boolean;
  /** The keyboard is up, as while a message is written. */
  readonly keyboard?: boolean;
  /** The conversation ends with a photo, which opens in Docs' viewer when tapped. */
  readonly attached?: boolean;
}

/**
 * Chat's levels, as the app gives them to the shell (`ChatApp.tsx`): its places, then a
 * conversation, then a thread in it. Where it is is written as its location, so that in two columns the two pages
 * keep to one place, as the app's do over the channel between them (decision 0128); here both
 * pages read the one state.
 */
function chatView(place: Place, go: (place: Place) => void, attached = false): AppView {
  const nav = (
    <ConversationNav list={list} selected={place === "conversation" ? "c1" : null} onSelect={() => go("conversation")} people={people} onMessagePerson={fn()} onNewChannel={fn()} onNewMessage={fn()} online={new Set([JONAS])} />
  );
  const pane = (
    <ConversationPane
      messages={
        <MessageList
          label="Messages in #platform-dev"
          messages={attached ? withPhoto : conversation}
          atStart
          start="This is the start of #platform-dev."
          readThrough={conversation[1]?.id ?? null}
          renderMessage={(m, grouped) => <MessageRow key={m.id} message={m} grouped={grouped} can={everything} on={{ ...on, onOpenThread: () => go("thread") }} />}
        />
      }
      composer={<ChatComposer placeholder="Message #platform-dev" draft={null} onDraft={fn()} onSend={fn()} onSchedule={fn()} attachments={[]} onAttach={fn()} onAttachPhotos={fn()} onTakePhoto={fn()} />}
      typing={["Jonas Weber"]}
    />
  );
  // A thread is a screen pushed over its conversation, with the system's Back (decision 0127);
  // in two columns it is pushed in the detail column, where the conversation is.
  const thread =
    root === undefined ? null : (
      <ThreadPane
        root={<MessageRow message={root} inThread can={everything} on={on} />}
        replyCount={replies.length}
        replies={replies.map((m) => (
          <MessageRow key={m.id} message={m} inThread can={everything} on={on} />
        ))}
        composer={<ChatComposer placeholder="Reply…" draft={null} onDraft={fn()} onSend={fn()} onSchedule={fn()} alsoTo="#platform-dev" attachments={[]} onAttach={fn()} onAttachPhotos={fn()} onTakePhoto={fn()} />}
        onClose={() => go("conversation")}
      />
    );
  // A file tapped in it is shown in Docs' viewer, a screen pushed over the conversation, from
  // which Open shows the system's share sheet (decision 0151).
  const viewer = (
    <FileViewer
      item={{ id: photo.id, name: photo.name ?? "", kind: "file", mediaType: photo.mediaType, size: photo.size, preview: null, checkOut: null }}
      folder=""
      onBack={() => go("conversation")}
      preview={{ kind: "image", url: storyUrl(photo.id) }}
      app={null}
      onOpen={fn()}
    />
  );
  const levels: AppLevel[] = [{ id: "places", title: "Chat", content: nav }];
  if (place !== "list") levels.push({ id: "list.c1", title: "#platform-dev", content: <ChatEnvironmentProvider value={{ ...environment, files: { url: storyUrl, open: () => go("file"), save: fn(), retry: fn() } }}>{pane}</ChatEnvironmentProvider>, task: true });
  if (place === "thread" && thread !== null) levels.push({ id: "item.m1", title: "Thread", content: thread, task: true });
  if (place === "file") levels.push({ id: `file.${photo.id}`, title: photo.name ?? "", content: viewer, task: true });
  return {
    title: levels.at(-1)?.title ?? "Chat",
    content: place === "list" ? nav : place === "thread" && thread !== null ? thread : place === "file" ? viewer : pane,
    levels: {
      levels,
      // Going back in the list's column of two leaves the conversation beside it.
      // The levels kept; in the list's column of two, going back leaves the conversation beside it.
      back: (depth, keepsChosen) => {
        if (depth < 2 && !keepsChosen) go("list");
        else if (depth < 3) go("conversation");
      },
      location: place,
      go: (to) => go(to === "thread" || to === "file" || to === "conversation" ? to : "list"),
      nothing: "No conversation chosen",
      create: { title: "New Message", kind: "compose", run: fn() },
    },
  };
}

/** One page of the app: the main one, or in two columns the detail column's. */
function Page({ chrome, role, columns, device, chat }: { readonly chrome: SystemChrome; readonly role: "main" | "detail"; readonly columns: 1 | 2; readonly device: Device; readonly chat: AppView }): ReactNode {
  const [state, dispatch] = useShellState(pinned, ["chat"]);
  const system = useMemo(() => ({ chrome, counts: unread, columns, role }), [chrome, columns, role]);
  const renderApp = (app: ShellApp): AppView => (app.id === "chat" ? chat : renderSampleApp(app));
  return <Shell apps={apps} state={state} onAction={dispatch} switcher={{ ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() }} device={device} system={system} onAsk={fn()} renderApp={renderApp} />;
}

function Screen({ bars, arrangement = "one", at, listOut = false, device = "iphone", pressed = false, keyboard = false, attached = false }: ScreenProps): ReactNode {
  const standIn = useStandIn();
  // The detail column's page tells the system only what it has drawn, which the main page has
  // described already; the stand-in draws the bars from the main page's description.
  const detailStandIn = useStandIn();
  const [place, setPlace] = useState<Place>(at);
  const chat = chatView(place, setPlace, attached);
  const two = arrangement !== "one";
  return (
    <SystemFrame
      standIn={standIn}
      bars={bars}
      arrangement={arrangement}
      listOut={listOut}
      keyboard={keyboard}
      apps={apps}
      // A conversation's people, star and details are items of the system's bar, which the iOS
      // shell's own work is adding to the contract.
      items={{ "chat:list.c1": [{ id: "people", title: "9 people" }, { id: "star", title: "Star" }, { id: "info", title: "Details" }] }}
      {...(two ? { detail: <Page chrome={detailStandIn.chrome} role="detail" columns={2} device={device} chat={chat} /> } : {})}
    >
      <Page chrome={standIn.chrome} role="main" columns={two ? 2 : 1} device={device} chat={chat} />
      {pressed && root !== undefined && (
        // The menu is the system's, with the items the Mac's right-click menu has (`MessageActions.tsx`).
        <SystemContextMenu
          label="Message actions"
          lifted={<MessageRow message={root} can={everything} on={on} />}
          strip={[
            { glyph: "👍", label: "React with 👍" },
            { glyph: "👀", label: "React with 👀" },
            { glyph: "✅", label: "React with ✅" },
            { glyph: "☺︎", label: "Add a reaction" },
          ]}
          groups={[
            [{ title: "Reply in thread" }],
            [{ title: "Edit" }, { title: "Pin" }, { title: "Save" }, { title: "Remind me", submenu: true }, { title: "Mark unread" }, { title: "Copy link" }],
            [{ title: "Delete", destructive: true }],
          ]}
        />
      )}
    </SystemFrame>
  );
}

const meta = {
  title: "Mockups/iOS Chat",
  component: Screen,
  decorators: [withPeople],
  parameters: { frame: false, sizeClasses: ["iphone"], playSize: "iphone", everyMode: true },
  args: { bars: "bottom", at: "conversation" },
} satisfies Meta<typeof Screen>;

export default meta;

/**
 * Two columns are two pages, each a web view of its own in the app (decision 0128). Here they
 * are in one document, so the two pages' main landmarks are not one document's two.
 */
const twoPages = {
  pagesInOne: true,
  a11y: { config: { rules: [{ id: "landmark-no-duplicate-main", enabled: false }, { id: "landmark-unique", enabled: false }] } },
} as const;
type Story = StoryObj<typeof meta>;

/**
 * Chat's first screen: its title in the system's bar, small as on every screen (Aaron,
 * decision 0142); the search field and the filters as iOS draws them; the conversations as iOS's
 * list, from edge to edge at the layout margin, under headings in the theme's own type.
 */
export const Conversations: Story = {
  args: { at: "list" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("option", { name: /^sync-engine/ })).toBeVisible();
    await expect(await canvas.findByRole("tab", { name: /^Chat/, selected: true })).toBeVisible();
    // The page draws no bar of its own.
    await expect(canvas.queryByRole("navigation", { name: "Apps" })).toBeNull();
  },
};

/** Choosing a conversation pushes it over the list, where the tab bar gives way, and the system's back button returns. */
export const OpeningAndBack: Story = {
  args: { at: "list" },
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("option", { name: /^platform-dev/ }));
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeVisible();
    await waitFor(() => expect(canvas.queryByRole("tablist", { name: /tab bar/ })).toBeNull());
    await userEvent.click(canvas.getByRole("button", { name: "Back to Chat" }));
    await waitFor(() => expect(canvas.queryByRole("feed", { name: "Messages in #platform-dev" })).toBeNull());
  },
};

/**
 * A conversation: its name in the system's bar, with its people, star and details; messages at
 * the layout margin in iOS's reading size; and the composer as a pill, with "+" before the words
 * for attaching and sending later, and the round arrow after them.
 */
export const Conversation: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Attach or send later" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Send" })).toBeDisabled();
    await expect(canvas.queryByRole("button", { name: "More ways to send" })).toBeNull();
  },
};

/**
 * The composer's "+": the photo library, the camera and Files, as iOS's own menus have them,
 * then sending later, which on the Mac is Send's own menu (decision 0142).
 */
export const AttachOrSendLater: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "Attach or send later" }));
    const menu = within(document.body).getByRole("menu", { name: "Attach or send later" });
    const items = within(menu).getAllByRole("menuitem").map((item) => item.textContent);
    await expect(items.slice(0, 3)).toEqual(["Photo Library", "Take Photo", "Choose File"]);
    await expect(items).toContain("Send later…");
  },
};

/**
 * A long press on a message: the system's own context menu (decision 0133), the message lifted
 * over the blurred screen, its quick reactions across the top, then what the Mac's right-click
 * menu has.
 */
export const MessageActions: Story = {
  args: { pressed: true },
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    const menu = await canvas.findByRole("menu", { name: "Message actions" });
    await expect(within(menu).getByRole("menuitem", { name: "Reply in thread" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "React with 👍" })).toBeVisible();
  },
};

/**
 * A thread: a screen pushed over its conversation, titled Thread, with the system's Back to
 * the conversation; the message it began from, its replies, and a composer that can also send
 * to the channel.
 */
export const Thread: Story = {
  args: { at: "thread" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Thread" })).toBeVisible();
    await expect(await canvas.findByRole("button", { name: "Back to #platform-dev" })).toBeVisible();
    await expect(canvas.getByText("Looking now.")).toBeVisible();
  },
};

/**
 * Writing in a conversation: the keyboard up, the page ending at it with the composer on it,
 * and the latest messages above it (decision 0131).
 */
export const Writing: Story = {
  args: { keyboard: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("button", { name: "Send" })).toBeVisible();
  },
};

/** Writing a reply in a thread, with the keyboard up. */
export const WritingInAThread: Story = {
  args: { at: "thread", keyboard: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Thread" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Send" })).toBeVisible();
  },
};

/** The Duo closed, in a thread: the system's bars down the side, the reply's composer above the keyboard's place. */
export const DuoClosedThread: Story = {
  args: { bars: "side", at: "thread" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Thread" })).toBeVisible();
  },
};

/** The iPhone Duo closed: the system's bars stand down the trailing side, and the list keeps clear of them. */
export const DuoClosedConversations: Story = {
  args: { bars: "side", at: "list" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("option", { name: /^sync-engine/ })).toBeVisible();
  },
};

/** The Duo closed, in a conversation: the composer stays in view above the keyboard's place. */
export const DuoClosedConversation: Story = {
  args: { bars: "side" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("button", { name: "Attach or send later" })).toBeVisible();
  },
};

/**
 * The iPhone Duo's inner display upright (669 × 951): what is chosen at the whole width, under
 * the bars along the top and bottom, and the list away (decision 0131).
 */
export const DuoOpen: Story = {
  args: { arrangement: "over" },
  parameters: { ...twoPages, sizeClasses: ["duo-open"], playSize: "duo-open" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeVisible();
    await waitFor(() => expect(canvas.getByRole("button", { name: "Show the list" })).toHaveAttribute("aria-expanded", "false"));
  },
};

/** The Duo upright, with the list slid out over what is chosen by the system's sidebar button. */
export const DuoOpenListOver: Story = {
  args: { arrangement: "over", listOut: true },
  parameters: { ...twoPages, sizeClasses: ["duo-open"], playSize: "duo-open" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("option", { name: /^sync-engine/ })).toBeVisible();
    await expect(canvas.getByRole("feed", { name: "Messages in #platform-dev" })).toBeInTheDocument();
  },
};

/** The Duo upright with nothing chosen: the list is out, so the screen is never empty. */
export const DuoOpenNothingChosen: Story = {
  args: { arrangement: "over", at: "list" },
  parameters: { ...twoPages, sizeClasses: ["duo-open"], playSize: "duo-open" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("option", { name: /^sync-engine/ })).toBeVisible();
    await expect(await canvas.findByText("No conversation chosen")).toBeInTheDocument();
  },
};

/**
 * The Duo opened like a book (951 × 669): the list as a panel of its own beside the
 * conversation, and the system's bars down the trailing side (decisions 0123, 0128 and 0131).
 */
export const DuoSideways: Story = {
  args: { bars: "side", arrangement: "beside" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("option", { name: /^platform-dev/ })).toBeVisible();
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeVisible();
  },
};

/** The Duo sideways: another conversation chosen in the list takes the place of the one beside it. */
export const DuoSidewaysChoosing: Story = {
  args: { bars: "side", arrangement: "beside", at: "list" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways", screenshots: false },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("No conversation chosen")).toBeVisible();
    await userEvent.click(await canvas.findByRole("option", { name: /^platform-dev/ }));
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeVisible();
    // The list stays in sight beside it.
    await expect(canvas.getByRole("option", { name: /^sync-engine/ })).toBeVisible();
  },
};

/** The iPad on its side: as the Duo sideways, with the tab bar floating at the top. */
export const IPadLandscape: Story = {
  args: { bars: "top", arrangement: "beside", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad-landscape"], playSize: "ipad-landscape" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeVisible();
  },
};

/** The Duo sideways, in a thread: it is pushed in the detail column, and the list stays beside it. */
export const DuoSidewaysThread: Story = {
  args: { bars: "side", arrangement: "beside", at: "thread" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Thread" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: /^sync-engine/ })).toBeVisible();
  },
};

/** The Duo upright, in a thread: pushed in the detail column, at the whole width, with the list away. */
export const DuoOpenThread: Story = {
  args: { arrangement: "over", at: "thread" },
  parameters: { ...twoPages, sizeClasses: ["duo-open"], playSize: "duo-open" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Thread" })).toBeVisible();
  },
};

/** The iPad upright, in a thread: as the Duo upright. */
export const IPadThread: Story = {
  args: { bars: "top", arrangement: "over", device: "ipad", at: "thread" },
  parameters: { ...twoPages, sizeClasses: ["ipad"], playSize: "ipad" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Thread" })).toBeVisible();
  },
};

/** The iPad upright: as the Duo upright, the conversation at the whole width and the list away. */
export const IPad: Story = {
  args: { bars: "top", arrangement: "over", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad"], playSize: "ipad" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("feed", { name: "Messages in #platform-dev" })).toBeVisible();
  },
};

/**
 * On iOS a tapped attachment opens in Docs' viewer, a screen pushed over the conversation with
 * the system's Back, not the Mac's sheet; an image too (decision 0151).
 */
export const OpeningAnAttachment: Story = {
  args: { attached: true },
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "Show Fjord at dusk.jpg" }));
    const viewer = await canvas.findByRole("region", { name: "Fjord at dusk.jpg" });
    await expect(viewer).toBeVisible();
    await expect(canvas.queryByRole("dialog")).toBeNull();
    // Shared with people is Docs' own; an attachment goes with its message. Saving is the share sheet's.
    await expect(within(viewer).queryByRole("button", { name: "Share" })).toBeNull();
    await expect(within(viewer).queryByRole("button", { name: "Download" })).toBeNull();
    await expect(within(viewer).getByRole("button", { name: "Open" })).toBeVisible();
    await userEvent.click(await canvas.findByRole("button", { name: "Back to #platform-dev" }));
    await waitFor(() => expect(canvas.queryByRole("region", { name: "Fjord at dusk.jpg" })).toBeNull());
  },
};

/** An attachment in the viewer: its name in the system's bar, and Open, to the share sheet. */
export const AttachmentInTheViewer: Story = {
  args: { attached: true, at: "file" },
};

/** In two columns the viewer is pushed in the detail column, where the conversation is. */
export const DuoSidewaysAttachment: Story = {
  args: { attached: true, at: "file", bars: "side", arrangement: "beside" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("option", { name: /^platform-dev/ })).toBeVisible();
    await expect(await canvas.findByRole("region", { name: "Fjord at dusk.jpg" })).toBeVisible();
  },
};
