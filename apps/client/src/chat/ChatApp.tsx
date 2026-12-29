/**
 * Chat in the shell (spec 8.1, 8.2; decisions 0057, 0058, 0059): the person's conversations,
 * one conversation with its thread, and what they do there, through the core's live queries and
 * calls. The components are `@scribant/ui`'s; this is where they meet the bridge.
 *
 * `useChatApp` keeps Chat's state above the shell, which asks every app for its title and
 * navigation as well as its content.
 */

import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import * as bridge from "@scribant/bridge";
import type {
  AccountView,
  ConversationEntry,
  DraftView,
  ConversationList,
  DirectoryView,
  GrantView,
  JsonValue,
  MessageView,
  ObjectView,
} from "@scribant/bridge";
import {
  Button,
  ChannelDetailsSheet,
  ChatComposer,
  ChatEnvironmentProvider,
  CHAT_NAV_PANE,
  ChatLayout,
  ChatPlaceholder,
  Composer,
  ConversationHeader,
  ConversationNav,
  ConversationPane,
  conversationTitle,
  MessageList,
  MessageRow,
  NewChannelSheet,
  NewMessageSheet,
  personColor,
  PostingBar,
  ThreadPane,
  useColumn,
  useStrings,
  type AppLevel,
  type AppView,
  type ChatEnvironment,
  type ChatComposerProps,
  type ComposerHandle,
  type Found,
  type Message,
  type MessageHandlers,
  type NotificationLevel,
} from "@scribant/ui";

import * as measure from "../measure.ts";
import {
  attachPasted,
  fileActions,
  useAttachments,
  useAttaching,
  useHeld,
  withProgress,
  type Held,
  type ViewFile,
} from "../attachments.ts";
import { useDropTarget } from "../drops.ts";
import { pickPhotos, takePhoto } from "../photos.ts";
import { usePlatform } from "../system/useIosShell.ts";
import { describe } from "../errors.ts";
import { useLooking } from "../looking.ts";
import { refusalText } from "../accounts.ts";
import type { AppCommands } from "../menu.ts";
import { useLive } from "../useLive.ts";
import { asLevel } from "../useNotificationSettings.ts";
import { usePresence, useRemembered, useVerbs } from "./hooks.ts";
import {
  abilities,
  everyConversation,
  linkedObject,
  markUnreadTargets,
  mayMentionAll,
  mayReply,
  mentionCandidates,
  objectLink,
  posting,
  readTarget,
  usedEmoji,
  type Verbs,
} from "./logic.ts";
import { chatLocation, type ChatLocation } from "./location.ts";
import { Previews } from "./Previews.tsx";

/** Chat's type names (decision 0052). */
const MESSAGE = "coldline.chat.message";
const CONVERSATIONS: readonly string[] = [
  "coldline.chat.channel",
  "coldline.chat.direct",
];
const MEMBERSHIP = "coldline.chat.membership";
const POSTER = "coldline.chat.poster";
const SPACE = "coldline.space";

export interface ChatAppProps {
  readonly account: AccountView;
  /** Tells the person something went wrong, in a banner. */
  readonly onError: (message: Message) => void;
  /** Opens a `coldline:` link, in whichever app shows what it names. */
  readonly onLink: (object: string) => void;
  /** On iOS, shows an attached file in Docs' viewer over the app (decision 0151); null on the Mac. */
  readonly onViewFile: ViewFile;
}

/** Something Chat is asked to show from outside: a link, a notification, mail to discuss. */
export interface ChatOpener {
  open(object: string): void;
  /**
   * Opens the direct conversation with `people`, making it if need be, with `body` in its
   * composer for the person to add to and send (decision 0069).
   */
  discuss(people: readonly string[], body: JsonValue): void;
  /** Opens the direct conversation with `person`, making it if need be. */
  talkTo(person: string): void;
}

function isStringList(value: unknown): value is readonly string[] {
  return Array.isArray(value) && value.every((v) => typeof v === "string");
}

function isIdOrNull(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

/** A body for the bridge: rich text is JSON. */
function json(body: unknown): JsonValue {
  return body as JsonValue;
}

/**
 * Chat for `account`: its title, its navigation for a narrow column's title panel, and its
 * screen. `opener` lets the rest of the app open a conversation or message in it.
 */
export function useChatApp(
  { account, onError, onLink, onViewFile }: ChatAppProps,
  opener: { current: ChatOpener | null },
): AppView & { readonly commands: AppCommands } {
  const t = useStrings();
  const me = account.user;
  const id = account.id;
  const fail = useCallback(
    (error: unknown) => onError(describe(error)),
    [onError],
  );

  const [chosen, setSelected] = useRemembered<string | null>(
    `coldline.chat.${id}.selected`,
    null,
    isIdOrNull,
  );
  const [recent, setRecent] = useRemembered<readonly string[]>(
    `coldline.chat.${id}.recentEmoji`,
    [],
    isStringList,
  );
  const reacted = useCallback(
    (emoji: string) => setRecent(usedEmoji(recent, emoji)),
    [recent, setRecent],
  );
  const [thread, setThread] = useState<string | null>(null);
  // How many times the person has chosen a conversation in the list (decision 0131).
  const [choices, chose] = useReducer((n: number) => n + 1, 0);
  // In iOS's stack (decision 0127): whether the conversation chosen is pushed over the list of
  // conversations. Chat opens on that list.
  const [opened, setOpened] = useState(false);
  const [sheet, setSheet] = useState<
    "newChannel" | "newMessage" | "details" | null
  >(null);
  // The space a new channel starts in, and which opening of the sheet this is: each starts afresh.
  const [newChannel, setNewChannel] = useState<{
    readonly space: string | null;
    readonly opening: number;
  }>({ space: null, opening: 0 });

  const directoryLive = useLive(id, { kind: "directory" });
  const directory: DirectoryView | null =
    directoryLive.state === "ready" ? directoryLive.value : null;
  const listLive = useLive(id, { kind: "conversations" });
  useEffect(() => {
    if (listLive.state === "ready") measure.usable();
  }, [listLive.state]);
  const list: ConversationList | null =
    listLive.state === "ready" ? listLive.value : null;
  // A list that cannot be read says why, rather than loading for ever.
  const listError =
    listLive.state === "failed" ? t(describe(listLive.error)) : null;
  const entries = useMemo(
    () => (list === null ? [] : everyConversation(list)),
    [list],
  );
  // What the person last chose, or else #home, where everyone is (decision 0061).
  const selected = chosen ?? directory?.home?.channel ?? null;
  const entry = entries.find((c) => c.id === selected) ?? null;

  const names = useMemo(
    () => new Map((directory?.people ?? []).map((p) => [p.id, p.name])),
    [directory],
  );
  const groups = useMemo(
    () => new Map((directory?.groups ?? []).map((g) => [g.id, g.name])),
    [directory],
  );
  const now = useCallback(() => new Date(), []);
  const environment = useMemo<ChatEnvironment>(
    () => ({
      me,
      person: (who) => ({
        name: names.get(who) ?? groups.get(who) ?? t("chat-app-someone"),
        color: personColor(who),
      }),
      imageUrl: (file) => bridge.blobUrl(id, file),
      files: fileActions(id, fail, onViewFile),
      openLink: (href) => {
        const object = linkedObject(href);
        if (object !== null) {
          onLink(object);
        } else {
          bridge.openLink(href).catch(fail);
        }
      },
      now,
    }),
    [me, names, groups, t, id, onLink, fail, now, onViewFile],
  );

  // A conversation that is gone, or no longer the person's to see, is let go.
  useEffect(() => {
    if (list !== null && selected !== null && entry === null) {
      setThread(null);
    }
  }, [list, selected, entry]);

  // Opening something from a link or a notification: a conversation, or the message's.
  // A message opened from elsewhere, landed on in its conversation and, for a reply, its thread.
  const [found, setFound] = useState<{
    readonly message: Found | null;
    readonly reply: Found | null;
  }>({ message: null, reply: null });
  const openObject = useCallback(
    (object: string): void => {
      setOpened(true);
      if (entries.some((c) => c.id === object)) {
        setSelected(object);
        setThread(null);
        return;
      }
      void (async () => {
        const opened: ObjectView | null = await bridge.object(id, object);
        if (opened !== null && CONVERSATIONS.includes(opened.typeName)) {
          setSelected(opened.id);
          setThread(null);
          return;
        }
        if (opened?.typeName !== MESSAGE || opened.parent === null) return;
        const at = Date.now();
        if (entries.some((c) => c.id === opened.parent)) {
          setSelected(opened.parent);
          setThread(null);
          setFound({ message: { id: opened.id, at }, reply: null });
          return;
        }
        // A reply: its thread, in its conversation.
        const root = await bridge.object(id, opened.parent);
        if (root?.typeName === MESSAGE && root.parent !== null) {
          setSelected(root.parent);
          setThread(root.id);
          setFound({
            message: { id: root.id, at },
            reply: { id: opened.id, at },
          });
        }
      })().catch(fail);
    },
    [entries, id, setSelected, fail],
  );
  // A draft put in a conversation from outside shows once its composer is made again.
  const [fresh, setFresh] = useState(0);
  opener.current = {
    open: openObject,
    talkTo: (person) => {
      direct([person]).then(choose).catch(fail);
    },
    discuss: (participants, body) => {
      direct(participants)
        .then(async (conversation) => {
          await bridge.saveDraft(id, conversation, body, []);
          setFresh((n) => n + 1);
          choose(conversation);
        })
        .catch(fail);
    },
  };

  const choose = (conversation: string): void => {
    measure.begin("switch-conversation", conversation);
    chose();
    setSelected(conversation);
    setThread(null);
    setOpened(true);
  };

  // Presence: typing in the open conversation; who is online, in direct conversations.
  const watched = useMemo(() => {
    const direct = (list?.direct ?? []).map((c) => c.id);
    return selected === null
      ? direct
      : [selected, ...direct.filter((c) => c !== selected)];
  }, [list, selected]);
  const presence = usePresence(id, watched);
  const online = useMemo(() => {
    const people = new Set<string>();
    for (const c of list?.direct ?? []) {
      for (const entry of presence.get(c.id)?.online ?? []) {
        if (entry.active && entry.user !== me) people.add(entry.user);
      }
    }
    return people;
  }, [list, presence, me]);

  const people = useMemo(
    () =>
      (directory?.people ?? [])
        .filter((p) => p.active)
        .map((p) => ({ id: p.id, name: p.name })),
    [directory],
  );

  /** The direct conversation with `participants`, made if there is none yet. */
  async function direct(participants: readonly string[]): Promise<string> {
    const wanted = [...participants].sort().join(",");
    const existing = (list?.direct ?? [])
      .concat(list?.starred.filter((c) => c.kind === "direct") ?? [])
      .find((c) => [...c.participants].sort().join(",") === wanted);
    if (existing !== undefined) return existing.id;
    const made = await bridge.newId();
    await bridge.act(id, "coldline.chat", "direct.open", null, {
      id: made,
      participants: [...participants],
    });
    return made;
  }
  const openDirect = (participants: readonly string[]): void => {
    direct(participants).then(choose).catch(fail);
  };

  const navigation = (
    <ChatNav
      list={list}
      selected={selected}
      open={opened}
      onSelect={choose}
      people={people}
      onMessagePerson={(person) => openDirect([person])}
      onNewChannel={(space) => {
        setNewChannel((before) => ({ space, opening: before.opening + 1 }));
        setSheet("newChannel");
      }}
      onNewMessage={() => setSheet("newMessage")}
      online={online}
    />
  );

  const title =
    entry === null
      ? t("chat-app-name")
      : conversationTitle(entry, environment.person, t);

  // Chat's sheets, drawn over whatever it shows.
  const sheets = (
    <ChatEnvironmentProvider value={environment}>
      <NewChannelSheetFor
        key={newChannel.opening}
        account={id}
        directory={directory}
        space={newChannel.space}
        isOpen={sheet === "newChannel"}
        onClose={() => setSheet(null)}
        onMade={choose}
        onFail={fail}
      />
      <NewMessageSheet
        isOpen={sheet === "newMessage"}
        onOpenChange={(open) => setSheet(open ? "newMessage" : null)}
        people={people.filter((p) => p.id !== me)}
        onOpen={(chosen) => {
          setSheet(null);
          openDirect(chosen);
        }}
      />
      {entry !== null && sheet === "details" && (
        <Details
          account={id}
          entry={entry}
          people={people}
          home={entry.id === directory?.home?.channel}
          connection={account.connection.kind}
          onClose={() => setSheet(null)}
          onLeft={() => setSelected(null)}
          onFail={fail}
        />
      )}
    </ChatEnvironmentProvider>
  );

  const conversation =
    entry === null ? (
      <ChatPlaceholder>
        {listError !== null
          ? t("chat-app-list-failed", { detail: listError })
          : t(list === null ? "chat-app-loading" : "chat-app-choose")}
      </ChatPlaceholder>
    ) : (
      <Conversation
        key={`${entry.id}:${fresh}`}
        account={id}
        me={me}
        entry={entry}
        directory={directory}
        typing={(presence.get(entry.id)?.typing ?? []).filter(
          (who) => who !== me,
        )}
        connection={account.connection.kind}
        recent={recent}
        onReacted={reacted}
        found={found.message}
        onOpenThread={setThread}
        onDetails={() => setSheet("details")}
        onFail={fail}
      />
    );
  const threadPane =
    entry === null || thread === null ? null : (
      <Thread
        key={thread}
        account={id}
        me={me}
        entry={entry}
        root={thread}
        found={found.reply}
        directory={directory}
        connection={account.connection.kind}
        recent={recent}
        onReacted={reacted}
        onClose={() => setThread(null)}
        onFail={fail}
      />
    );

  const content = (
    <ChatEnvironmentProvider value={environment}>
      <ChatLayout
        nav={navigation}
        conversation={conversation}
        {...(threadPane === null ? {} : { thread: threadPane })}
      />
      {sheets}
    </ChatEnvironmentProvider>
  );

  // In iOS's stack (decision 0127): the conversations; the one chosen over them; and over that,
  // a thread of it. Another conversation or thread is a screen of its own.
  const within = (node: ReactNode): ReactNode => (
    <ChatEnvironmentProvider value={environment}>
      {node}
    </ChatEnvironmentProvider>
  );
  const levels: AppLevel[] = [
    { id: "places", title: t("chat-app-name"), content: within(navigation) },
  ];
  if (opened && entry !== null) {
    // Who is in it, its star and its details are items of its bar (decision 0130).
    const starred = entry.starred;
    const target = entry.id;
    levels.push({
      id: `list.${entry.id}`,
      title,
      content: within(conversation),
      task: true,
      items: [
        {
          id: "people",
          title: t("chat-app-people"),
          run: () => setSheet("details"),
        },
        {
          id: starred ? "unstar" : "star",
          title: t(starred ? "chat-app-unstar" : "chat-app-star"),
          run: () => bridge.star(id, target, !starred).catch(fail),
        },
        {
          id: "info",
          title: t("chat-app-details"),
          run: () => setSheet("details"),
        },
      ],
    });
    if (threadPane !== null && thread !== null) {
      levels.push({
        id: `item.${thread}`,
        title: t("chat-app-thread"),
        content: within(threadPane),
        task: true,
      });
    }
  }

  // Where Chat is, for the other page of two columns to follow (decision 0128).
  const location = JSON.stringify({
    selected: chosen,
    opened,
    thread,
  } satisfies ChatLocation);
  const go = useCallback(
    (to: string) => {
      const where = chatLocation(to);
      if (where === null) return;
      setSelected(where.selected);
      setOpened(where.opened);
      setThread(where.thread);
    },
    [setSelected],
  );

  // The menu bar's commands (decision 0074).
  const commands: AppCommands = {
    file: [
      {
        id: "new-message",
        label: t("chat-command-new-message"),
        shortcut: "Meta+N",
        enabled: true,
        run: () => setSheet("newMessage"),
      },
      {
        id: "new-channel",
        label: t("chat-command-new-channel"),
        shortcut: "Shift+Meta+N",
        enabled: true,
        // Afresh each time, in the first space the user may make channels in.
        run: () => {
          setNewChannel((before) => ({
            space: null,
            opening: before.opening + 1,
          }));
          setSheet("newChannel");
        },
      },
    ],
    menu: null,
  };

  return {
    title,
    navigator: (
      <ChatEnvironmentProvider value={environment}>
        {navigation}
      </ChatEnvironmentProvider>
    ),
    navigatorBelow: CHAT_NAV_PANE,
    content,
    levels: {
      levels,
      back: (depth) => {
        if (depth < 3) setThread(null);
        if (depth < 2) setOpened(false);
      },
      around: sheets,
      location,
      go,
      nothing: t("chat-app-choose"),
      chosen: choices,
      create: {
        title: t("chat-command-new-message"),
        kind: "compose",
        run: () => setSheet("newMessage"),
      },
    },
    commands,
  };
}

interface ChatNavProps {
  readonly list: ConversationList | null;
  readonly selected: string | null;
  /** Whether what is selected is open: in iOS's stack, a screen of its own. */
  readonly open: boolean;
  readonly onSelect: (conversation: string) => void;
  readonly people: readonly { readonly id: string; readonly name: string }[];
  readonly onMessagePerson: (person: string) => void;
  readonly onNewChannel: (space: string) => void;
  readonly onNewMessage: () => void;
  readonly online: ReadonlySet<string>;
}

/** The navigation, which closes the column's title panel once something is chosen there. */
function ChatNav({
  list,
  onSelect,
  onMessagePerson,
  onNewChannel,
  onNewMessage,
  ...rest
}: ChatNavProps): ReactNode {
  const { closeNavigator } = useColumn();
  const then =
    <A extends unknown[]>(act: (...args: A) => void) =>
    (...args: A): void => {
      act(...args);
      closeNavigator();
    };
  return (
    <ConversationNav
      list={list ?? { starred: [], spaces: [], direct: [], others: [] }}
      onSelect={then(onSelect)}
      onMessagePerson={then(onMessagePerson)}
      onNewChannel={then(onNewChannel)}
      onNewMessage={then(onNewMessage)}
      {...rest}
    />
  );
}

/** A rich-text body as the composer gives it; the bridge takes JSON. */
type Body = Parameters<Parameters<typeof ChatComposer>[0]["onSend"]>[0];

interface MessageProps {
  readonly account: string;
  readonly me: string;
  /** The conversation it is in, and whether that is archived. */
  readonly conversation: string;
  readonly archived: boolean;
  readonly message: MessageView;
  /** The message before it, to mark unread from; `null` when there is none, or in a thread. */
  readonly unreadFrom: string | null;
  readonly verbs: Verbs;
  readonly grouped?: boolean;
  readonly inThread?: boolean;
  readonly myGroups: readonly string[];
  readonly recent: readonly string[];
  readonly onReacted: (emoji: string) => void;
  readonly onOpenThread?: (message: string) => void;
  readonly onFail: (error: unknown) => void;
  /** This device's uploads of files to attach, by file. */
  readonly uploads: ReadonlyMap<string, bridge.UploadView>;
  /** The change held for its files, if one is. */
  readonly held: Held | undefined;
}

/**
 * One message, with what the person may do to it, editing in place, its files with their
 * progress, and its link previews.
 */
// Memoised: a conversation's update, or one to the list, Home or someone typing, draws again
// only the messages that changed (decision 0089). Each prop is a value or a stable function.
const ChatMessage = memo(function ChatMessage({
  account,
  me,
  conversation,
  archived,
  message,
  unreadFrom,
  verbs,
  grouped = false,
  inThread = false,
  myGroups,
  recent,
  onReacted,
  onOpenThread,
  onFail,
  uploads,
  held,
}: MessageProps): ReactNode {
  const t = useStrings();
  const [editing, setEditing] = useState(false);
  const on: MessageHandlers = {
    onReact: (emoji, react) => {
      if (react) onReacted(emoji);
      bridge.react(account, message.id, emoji, react).catch(onFail);
    },
    ...(onOpenThread === undefined
      ? {}
      : { onOpenThread: () => onOpenThread(message.id) }),
    onEdit: () => setEditing(true),
    onDelete: () => bridge.deleteMessage(account, message.id).catch(onFail),
    onPin: (pin) => bridge.pin(account, message.id, pin).catch(onFail),
    onSave: (save) =>
      bridge.saveMessage(account, message.id, save).catch(onFail),
    onRemind: (at) =>
      bridge
        .remind(account, message.id, at === null ? null : at.toISOString())
        .catch(onFail),
    onCopyLink: () => {
      navigator.clipboard.writeText(objectLink(message.id)).catch(onFail);
    },
    ...(unreadFrom === null
      ? {}
      : {
          onMarkUnread: () =>
            bridge.markRead(account, conversation, unreadFrom).catch(onFail),
        }),
    onDiscard: () => {
      const change = message.refused?.change ?? held?.change;
      if (change !== undefined) bridge.discard(account, change).catch(onFail);
    },
  };
  const stopped = held?.stopped ?? null;
  return (
    <MessageRow
      message={{
        ...message,
        attachments: withProgress(message.attachments, uploads),
      }}
      {...(stopped === null
        ? {}
        : {
            stopped: {
              name: stopped.name,
              onRetry: () =>
                bridge.retryUpload(account, stopped.id).catch(onFail),
            },
          })}
      grouped={grouped}
      inThread={inThread}
      can={abilities(message, verbs, me, archived)}
      on={on}
      myGroups={myGroups}
      recentEmoji={recent}
      {...(message.refused === null
        ? {}
        : { refusal: t(refusalText(message.refused.refusal)) })}
      {...(editing && message.body !== null
        ? {
            editor: (
              <EditMessage
                body={message.body}
                onCancel={() => setEditing(false)}
                onSave={(body) => {
                  setEditing(false);
                  bridge
                    .editMessage(account, message.id, json(body), null)
                    .catch(onFail);
                }}
              />
            ),
          }
        : {})}
      previews={<Previews account={account} body={message.body} />}
    />
  );
});

/** A message being edited in place: its text in a composer, focused, with Save and Cancel. */
function EditMessage({
  body,
  onSave,
  onCancel,
}: {
  readonly body: Record<string, unknown>;
  readonly onSave: (body: Body) => void;
  readonly onCancel: () => void;
}): ReactNode {
  const t = useStrings();
  const composer = useRef<ComposerHandle>(null);
  useEffect(() => composer.current?.focus(), []);
  return (
    <Composer
      ref={composer}
      placeholder={t("chat-app-edit-placeholder")}
      sendKey="enter"
      initialContent={body}
      sendLabel={t("chat-app-edit-save")}
      actions={
        <Button variant="quiet" onPress={onCancel}>
          {t("chat-app-edit-cancel")}
        </Button>
      }
      onSend={onSave}
    />
  );
}

/**
 * How often, at most, the page tells the core the person is typing. The core sends a signal
 * every 3 seconds, and one lapses after 6 (spec 5.8): told more often than it sends, the core
 * sends each as soon as it is due. Told only every 3 seconds, a signal that came a moment
 * early was dropped, and the next came after the last had lapsed, so "is typing" blinked.
 */
const TYPING_EVERY_MS = 1000;

function useTyping(account: string, container: string): () => void {
  const last = useRef(0);
  useEffect(
    () => () => {
      bridge
        .stopTyping(account, container)
        .catch((error: unknown) => console.debug("stopping typing", error));
    },
    [account, container],
  );
  return () => {
    const at = Date.now();
    if (at - last.current < TYPING_EVERY_MS) return;
    last.current = at;
    bridge
      .typing(account, container)
      .catch((error: unknown) =>
        console.debug("saying the user is typing", error),
      );
  };
}

interface ConversationProps {
  readonly account: string;
  readonly me: string;
  readonly entry: ConversationEntry;
  readonly directory: DirectoryView | null;
  readonly typing: readonly string[];
  readonly connection: string;
  readonly recent: readonly string[];
  /** A message to land on, opened from elsewhere. */
  readonly found: Found | null;
  readonly onReacted: (emoji: string) => void;
  readonly onOpenThread: (message: string) => void;
  readonly onDetails: () => void;
  readonly onFail: (error: unknown) => void;
}

const NO_MESSAGES: readonly MessageView[] = [];
const NO_GROUPS: readonly string[] = [];

/**
 * `messages`, keeping the object it gave before for each message that has not changed, so a
 * memoised row sees the same message and is not drawn again (decision 0089).
 */
function useKept(messages: readonly MessageView[]): readonly MessageView[] {
  const kept = useRef(
    new Map<string, { readonly json: string; readonly message: MessageView }>(),
  );
  return useMemo(() => {
    const before = kept.current;
    const now = new Map<
      string,
      { readonly json: string; readonly message: MessageView }
    >();
    const shown = messages.map((message) => {
      const json = JSON.stringify(message);
      const was = before.get(message.id);
      const same =
        was !== undefined && was.json === json ? was.message : message;
      now.set(message.id, { json, message: same });
      return same;
    });
    kept.current = now;
    return shown;
  }, [messages]);
}

/**
 * How many of a conversation's newest messages show when it opens, and how many more each time
 * the person scrolls up to the oldest shown: a long conversation is as quick to open as a
 * short one, however much of it the Mac holds (decision 0089). Fifty fill a tall window; one that
 * shows the oldest of them with room above widens at once, as scrolling up to it does.
 */
const WINDOW = 50;

/** One conversation: its header, messages and composer, read as the person looks at it. */
function Conversation({
  account,
  me,
  entry,
  directory,
  typing,
  connection,
  recent,
  found,
  onReacted,
  onOpenThread,
  onDetails,
  onFail,
}: ConversationProps): ReactNode {
  const t = useStrings();
  const { person } = useChatPerson(directory);
  const [newest, setNewest] = useState(WINDOW);
  const live = useLive(
    account,
    {
      kind: "conversation",
      conversation: entry.id,
      newest,
      ...(found === null ? {} : { through: found.id }),
    },
    entry.id,
  );
  const object = useLive(account, { kind: "object", id: entry.id });
  const annotations = useLive(
    account,
    entry.kind === "direct" ? null : { kind: "annotations", object: entry.id },
  );
  const version = object.state === "ready" ? (object.value?.version ?? 0) : 0;
  const verbs = useVerbs(account, entry.id, `${version}|${connection}`);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const looking = useLooking();
  const onTyping = useTyping(account, entry.id);
  const name = conversationTitle(entry, person, t);
  const uploads = useAttaching(account);
  const held = useHeld(account, uploads);
  const area = useRef<HTMLDivElement>(null);
  // Where the "New" line goes: the read mark as it was when the conversation was opened.
  const [seenFrom] = useState(entry.readThrough);

  const messages = useKept(
    live.state === "ready" ? live.value.messages : NO_MESSAGES,
  );
  const unreadFrom = useMemo(() => markUnreadTargets(messages), [messages]);
  const byId = useMemo(
    () => new Map(messages.map((m) => [m.id, m])),
    [messages],
  );
  // Timings (decision 0089): the conversation shown after it was chosen; a message sent here
  // shown, before the server answers.
  useEffect(() => {
    if (live.state !== "ready" || live.stale === true) return;
    measure.painted("switch-conversation", entry.id, live.at);
    const sending = measure.timing("send", entry.id);
    const before = sending?.data;
    if (
      before instanceof Set &&
      live.value.messages.some(
        (m) => m.pending && m.author === me && !before.has(m.id),
      )
    ) {
      measure.painted("send", entry.id, live.at);
    }
  }, [live, entry.id, me]);
  useEffect(() => {
    if (!looking || live.state !== "ready") return;
    const through = readTarget(live.value.messages, entry.readThrough);
    if (through !== null) {
      bridge.markRead(account, entry.id, through).catch(onFail);
    }
  }, [looking, live, entry.readThrough, entry.id, account, onFail]);

  const members =
    entry.kind === "direct"
      ? entry.participants.length + 1
      : annotations.state === "ready"
        ? new Set(
            annotations.value
              .filter((a) => a.kind === MEMBERSHIP && a.holder !== null)
              .map((a) => a.holder),
          ).size
        : undefined;

  if (live.state === "failed") {
    return (
      <ChatPlaceholder>
        {t("chat-app-failed", { detail: t(describe(live.error)) })}
      </ChatPlaceholder>
    );
  }
  if (live.state === "loading") {
    return <ChatPlaceholder>{t("chat-app-loading")}</ChatPlaceholder>;
  }
  const view = live.value;
  const foot = posting(entry, verbs);
  const myGroups = directory?.myGroups ?? NO_GROUPS;

  return (
    <div ref={area} className="drop-area">
      <ConversationPane
        header={
          <ConversationHeader
            conversation={entry}
            {...(members === undefined ? {} : { people: members })}
            onStar={(star) =>
              bridge.star(account, entry.id, star).catch(onFail)
            }
            onDetails={onDetails}
          />
        }
        messages={
          <MessageList
            label={t("chat-app-messages-in", { name })}
            messages={messages}
            atStart={view.atStart}
            start={t("chat-app-start", { name })}
            loadingOlder={loadingOlder || live.stale === true}
            readThrough={seenFrom}
            found={found}
            onLoadOlder={() => {
              if (loadingOlder || live.stale === true) return;
              // Older messages the Mac holds show at once; past them, they are read back first.
              if (view.olderHeld) {
                setNewest(view.messages.length + WINDOW);
                return;
              }
              if (connection !== "live") return;
              setLoadingOlder(true);
              bridge
                .loadOlder(account, entry.id)
                .then(() => setNewest(view.messages.length + WINDOW))
                .catch(onFail)
                .finally(() => setLoadingOlder(false));
            }}
            renderMessage={(shown, grouped) => {
              const message = byId.get(shown.id);
              return message === undefined ? null : (
                <ChatMessage
                  key={message.id}
                  account={account}
                  me={me}
                  conversation={entry.id}
                  archived={entry.archived}
                  message={message}
                  unreadFrom={unreadFrom.get(message.id) ?? null}
                  verbs={verbs}
                  grouped={grouped}
                  myGroups={myGroups}
                  recent={recent}
                  onReacted={onReacted}
                  onOpenThread={onOpenThread}
                  onFail={onFail}
                  uploads={uploads}
                  held={held.get(message.id)}
                />
              );
            }}
          />
        }
        typing={typing.map((who) => person(who).name)}
        composer={
          foot === "compose" ? (
            <ChatComposerFor
              account={account}
              on={entry.id}
              draft={view.draft}
              uploads={uploads}
              area={area}
              placeholder={t("chat-app-message-to", { name })}
              mentions={(query) =>
                mentionCandidates(
                  directory,
                  query,
                  me,
                  mayMentionAll(entry, verbs),
                )
              }
              imageUrl={(file) => bridge.blobUrl(account, file)}
              onTyping={onTyping}
              onSent={() => {
                measure.begin(
                  "send",
                  entry.id,
                  new Set(messages.map((m) => m.id)),
                );
                bridge
                  .stopTyping(account, entry.id)
                  .catch((error: unknown) =>
                    console.debug("stopping typing", error),
                  );
              }}
              onFail={onFail}
            />
          ) : foot === "join" ? (
            <PostingBar
              action={
                <Button
                  variant="primary"
                  onPress={() =>
                    bridge
                      .act(account, "coldline.chat", "channel.join", entry.id, {
                        channel: entry.id,
                      })
                      .catch(onFail)
                  }
                >
                  {t("chat-app-join")}
                </Button>
              }
            >
              {t("chat-app-reading", { name })}
            </PostingBar>
          ) : (
            <PostingBar>
              {t(
                foot === "archived"
                  ? "chat-app-archived"
                  : "chat-app-read-only",
              )}
            </PostingBar>
          )
        }
      />
    </div>
  );
}

interface ChatComposerForProps extends Pick<
  ChatComposerProps,
  "placeholder" | "mentions" | "imageUrl" | "onTyping" | "alsoTo"
> {
  readonly account: string;
  /** The conversation, or for a reply, the message it answers. */
  readonly on: string;
  readonly draft: DraftView | null;
  readonly uploads: ReadonlyMap<string, bridge.UploadView>;
  /** Where files dropped are attached to this composer: its conversation, or its thread. */
  readonly area: RefObject<HTMLDivElement | null>;
  /** Called as a message is sent. */
  readonly onSent?: () => void;
  readonly onFail: (error: unknown) => void;
}

/**
 * Chat's composer for a conversation or thread, with the files attached to it (decision 0076):
 * from Attach, a paste, or a drop on its conversation. Its draft keeps them; Send posts them.
 */
function ChatComposerFor({
  account,
  on,
  draft,
  uploads,
  area,
  onSent,
  onFail,
  ...rest
}: ChatComposerForProps): ReactNode {
  const t = useStrings();
  const files = useAttachments(
    account,
    draft?.attachments ?? [],
    uploads,
    draft?.attachments ?? [],
  );
  const attached = (done: readonly bridge.UploadView[]) => files.add(done);
  const dropping = useDropTarget(area, (drop) => {
    bridge.attachDropped(account, drop).then(attached).catch(onFail);
  });
  const ids = [...files.ids];
  // On iOS the "+" also attaches from the photo library and the camera (decision 0142).
  const ios = usePlatform() === "ios";
  return (
    <ChatComposer
      {...rest}
      draft={draft === null ? null : { ...draft, attachments: files.views }}
      attachments={files.views}
      dropping={dropping}
      onAttach={() => {
        bridge
          .attachChosen(account, t("chat-app-attach-title"))
          .then(attached)
          .catch(onFail);
      }}
      {...(ios
        ? {
            onAttachPhotos: () => {
              pickPhotos(account, ids.length).then(attached).catch(onFail);
            },
            onTakePhoto: () => {
              takePhoto(account, ids.length, t("attach-photo-name")).then(attached).catch(onFail);
            },
          }
        : {})}
      onPasteFiles={(pasted) => {
        attachPasted(account, pasted, t("chat-app-pasted-name"))
          .then(attached)
          .catch(onFail);
      }}
      onRemoveAttachment={files.remove}
      onDraft={(body) =>
        (body === null
          ? bridge.clearDraft(account, on)
          : bridge.saveDraft(account, on, json(body), ids)
        )
          .then(files.saved)
          .catch(onFail)
      }
      onSchedule={(body, at) =>
        bridge
          .scheduleMessage(account, on, json(body), ids, at.toISOString())
          .then(files.saved)
          .catch(onFail)
      }
      onSend={(body: Body, also) => {
        onSent?.();
        files.clear();
        bridge
          .postMessage(account, on, json(body), ids, also)
          .then(() => bridge.clearDraft(account, on))
          .catch(onFail);
      }}
    />
  );
}

/** Names for people and groups from the directory, for text built outside the components. */
function useChatPerson(directory: DirectoryView | null): {
  readonly person: (id: string) => {
    readonly name: string;
    readonly color: ReturnType<typeof personColor>;
  };
} {
  const t = useStrings();
  return useMemo(() => {
    const names = new Map([
      ...(directory?.people ?? []).map((p) => [p.id, p.name] as const),
      ...(directory?.groups ?? []).map((g) => [g.id, g.name] as const),
    ]);
    return {
      person: (id: string) => ({
        name: names.get(id) ?? t("chat-app-someone"),
        color: personColor(id),
      }),
    };
  }, [directory, t]);
}

interface ThreadProps {
  readonly account: string;
  readonly me: string;
  readonly entry: ConversationEntry;
  readonly root: string;
  /** A reply to land on, opened from elsewhere. */
  readonly found: Found | null;
  readonly directory: DirectoryView | null;
  readonly connection: string;
  readonly recent: readonly string[];
  readonly onReacted: (emoji: string) => void;
  readonly onClose: () => void;
  readonly onFail: (error: unknown) => void;
}

/** A message's thread: the message, its replies, and a reply, which may go to the channel too. */
function Thread({
  account,
  me,
  entry,
  root,
  found,
  directory,
  connection,
  recent,
  onReacted,
  onClose,
  onFail,
}: ThreadProps): ReactNode {
  const t = useStrings();
  const { person } = useChatPerson(directory);
  const live = useLive(account, { kind: "thread", message: root });
  const object = useLive(account, { kind: "object", id: entry.id });
  const version = object.state === "ready" ? (object.value?.version ?? 0) : 0;
  const verbs = useVerbs(account, entry.id, `${version}|${connection}`);
  const onTyping = useTyping(account, entry.id);
  const uploads = useAttaching(account);
  const held = useHeld(account, uploads);
  const area = useRef<HTMLDivElement>(null);
  // Reading the thread reads the replies in it that are about the person: their notifications
  // are marked read while they look, as new replies come (decision 0088).
  const looking = useLooking();
  const shown = live.state === "ready" ? live.value.replies.length : null;
  useEffect(() => {
    if (!looking || shown === null) return;
    bridge.readNotificationsUnder(account, root).catch(onFail);
  }, [looking, shown, account, root, onFail]);
  if (live.state !== "ready") {
    return (
      <ThreadPane
        root={null}
        replyCount={0}
        replies={null}
        composer={null}
        onClose={onClose}
      />
    );
  }
  const view = live.value;
  const newestReply = view.replies.at(-1);
  const myGroups = directory?.myGroups ?? NO_GROUPS;
  const row = (message: MessageView): ReactNode => (
    <ChatMessage
      key={message.id}
      account={account}
      me={me}
      conversation={entry.id}
      archived={entry.archived}
      message={message}
      unreadFrom={null}
      verbs={verbs}
      inThread
      myGroups={myGroups}
      recent={recent}
      onReacted={onReacted}
      onFail={onFail}
      uploads={uploads}
      held={held.get(message.id)}
    />
  );
  return (
    <div ref={area} className="drop-area">
      <ThreadPane
        root={view.root === null ? null : row(view.root)}
        replyCount={view.replies.length}
        found={found}
        {...(newestReply !== undefined && newestReply.author === me
          ? { ownNewest: newestReply.id }
          : {})}
        replies={view.replies.map(row)}
        composer={
          view.root !== null && mayReply(entry, verbs) ? (
            <ChatComposerFor
              account={account}
              on={root}
              draft={view.draft}
              uploads={uploads}
              area={area}
              placeholder={t("chat-app-reply")}
              mentions={(query) =>
                mentionCandidates(
                  directory,
                  query,
                  me,
                  mayMentionAll(entry, verbs),
                )
              }
              imageUrl={(file) => bridge.blobUrl(account, file)}
              onTyping={onTyping}
              {...(entry.kind === "direct"
                ? {}
                : { alsoTo: conversationTitle(entry, person, t) })}
              onFail={onFail}
            />
          ) : null
        }
        onClose={onClose}
      />
    </div>
  );
}

interface NewChannelSheetForProps {
  readonly account: string;
  readonly directory: DirectoryView | null;
  /** The space it starts in, if it may be made there. */
  readonly space: string | null;
  readonly isOpen: boolean;
  readonly onClose: () => void;
  readonly onMade: (channel: string) => void;
  readonly onFail: (error: unknown) => void;
}

/** A new channel, in a space where the person may make one: `create_child` on it. */
function NewChannelSheetFor({
  account,
  directory,
  space: startIn,
  isOpen,
  onClose,
  onMade,
  onFail,
}: NewChannelSheetForProps): ReactNode {
  const [spaces, setSpaces] = useState<
    readonly { readonly id: string; readonly name: string }[]
  >([]);
  useEffect(() => {
    if (!isOpen) return;
    let live = true;
    const all = (directory?.navigation ?? []).filter(
      (n) => n.typeName === SPACE,
    );
    void Promise.all(
      all.map((space) =>
        bridge
          .verbs(account, space.id)
          .then((view) =>
            view.verbs.includes("create_child")
              ? [{ id: space.id, name: space.name }]
              : [],
          )
          .catch(() => []),
      ),
    ).then((found) => {
      if (live)
        setSpaces(found.flat().sort((a, b) => a.name.localeCompare(b.name)));
    });
    return () => {
      live = false;
    };
  }, [isOpen, directory, account]);
  return (
    <NewChannelSheet
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      spaces={spaces}
      {...(startIn === null ? {} : { defaultSpace: startIn })}
      onNewSpace={(space) =>
        bridge
          .createSpace(account, space.name, space.description, !space.open)
          .catch((error: unknown) => {
            onFail(error);
            return null;
          })
      }
      onCreate={(channel) => {
        onClose();
        bridge
          .newId()
          .then(async (made) => {
            await bridge.act(account, "coldline.chat", "channel.create", null, {
              id: made,
              space: channel.space,
              name: channel.name,
              kind: channel.kind,
              ...(channel.topic === null ? {} : { topic: channel.topic }),
            });
            onMade(made);
          })
          .catch(onFail);
      }}
    />
  );
}

interface DetailsProps {
  readonly account: string;
  readonly entry: ConversationEntry;
  /** Whether it is the org's #home (decision 0061). */
  readonly home: boolean;
  readonly people: readonly { readonly id: string; readonly name: string }[];
  readonly connection: string;
  readonly onClose: () => void;
  readonly onLeft: () => void;
  readonly onFail: (error: unknown) => void;
}

/**
 * A conversation's details. Who joined comes from their memberships; who was added to a private
 * channel, and an announcement channel's posters, from its grants, which the server gives when
 * online.
 */
function Details({
  account,
  entry,
  people,
  home,
  connection,
  onClose,
  onLeft,
  onFail,
}: DetailsProps): ReactNode {
  const object = useLive(account, { kind: "object", id: entry.id });
  const annotations = useLive(
    account,
    entry.kind === "direct" ? null : { kind: "annotations", object: entry.id },
  );
  const version = object.state === "ready" ? (object.value?.version ?? 0) : 0;
  const verbs = useVerbs(account, entry.id, `${version}|${connection}`);
  const [grants, setGrants] = useState<readonly GrantView[]>([]);
  const outbox = useLive(account, { kind: "outbox" });
  const changes = outbox.state === "ready" ? outbox.value.length : 0;
  const level = useLive(account, {
    kind: "notificationLevel",
    container: entry.id,
  });
  useEffect(() => {
    if (entry.kind !== "private" && entry.kind !== "announcement") return;
    let live = true;
    bridge
      .grants(account, entry.id)
      .then((found) => {
        if (live) setGrants(found);
      })
      .catch((error: unknown) =>
        console.debug("the channel's grants are not known", error),
      );
    return () => {
      live = false;
    };
  }, [account, entry.id, entry.kind, changes, connection]);

  const body = object.state === "ready" ? (object.value?.body ?? {}) : {};
  const joined =
    annotations.state === "ready"
      ? [
          ...new Set(
            annotations.value
              .filter((a) => a.kind === MEMBERSHIP && a.holder !== null)
              .map((a) => a.holder ?? ""),
          ),
        ]
      : [];
  const added = [
    ...new Set(grants.filter((g) => g.field === null).map((g) => g.principal)),
  ];
  const posters = [
    ...new Set(
      grants
        .filter((g) => g.role === POSTER && g.field === null)
        .map((g) => g.principal),
    ),
  ];
  const act = (name: string, input: Record<string, JsonValue>): void => {
    bridge
      .act(account, "coldline.chat", name, entry.id, {
        channel: entry.id,
        ...input,
      })
      .catch(onFail);
  };

  return (
    <ChannelDetailsSheet
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      conversation={entry}
      description={
        typeof body["description"] === "string" ? body["description"] : null
      }
      mentionAll={body["mention_all"] === true}
      members={entry.kind === "private" ? added : joined}
      posters={posters}
      canEdit={verbs?.has("edit") ?? false}
      canShare={verbs?.has("share") ?? false}
      addable={people}
      home={home}
      onSave={(changes) =>
        act("channel.update", {
          base: version,
          name: changes.name,
          topic: changes.topic,
          description: changes.description,
          ...(entry.kind === "announcement"
            ? {}
            : { mention_all: changes.mentionAll }),
        })
      }
      onArchive={(archived) =>
        act(archived ? "channel.archive" : "channel.unarchive", {
          base: version,
        })
      }
      onLeave={() => {
        act("channel.leave", {});
        onLeft();
      }}
      onAdd={(principal) => act("channel.add", { principal })}
      onRemove={(principal) => act("channel.remove", { principal })}
      {...(level.state === "ready"
        ? {
            notifications: {
              level: asLevel(level.value.level),
              inherited: asLevel(level.value.inherited) ?? "mentions",
              onLevel: (next: NotificationLevel | null) => {
                bridge
                  .setNotificationLevel(account, entry.id, next)
                  .catch(onFail);
              },
            },
          }
        : {})}
    />
  );
}
