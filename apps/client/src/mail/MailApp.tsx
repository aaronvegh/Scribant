/**
 * Mail in the shell (spec 8.3, 9.6; decisions 0068, 0069): the user's mailboxes, a list, the open
 * conversation, writing mail and Mail's settings, through the core's live queries and calls. The
 * components are `@scribant/ui`'s; this is where they meet the bridge.
 *
 * `useMailApp` keeps Mail's state above the shell, which asks every app for its title and
 * navigation as well as its content.
 */

import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type ReactNode,
} from "react";
import * as bridge from "@scribant/bridge";
import type {
  AccountView,
  DirectoryView,
  JsonValue,
  MailConversationView,
  MailDraftView,
  MailItemView,
  MailRow as BridgeRow,
} from "@scribant/bridge";
import {
  ChatEnvironmentProvider,
  DraftListPane,
  emptyMail,
  folderKey,
  MailDraftPreview,
  MailLayout,
  MailListPane,
  mailboxName,
  MailNav,
  MailPlaceholder,
  MailReader,
  MailSettingsSheet,
  inTicketView,
  QuarantineMark,
  quarantineReason,
  samePlace,
  TicketMarks,
  ticketOf,
  TicketViewPicker,
  useChat,
  useColumn,
  useStrings,
  type AppLevel,
  type AppView,
  type Composed,
  type Mailbox,
  type MailDraft,
  type MailFolder,
  type MailItem,
  type MailListActions,
  type MailNavigationData,
  type MailPlace,
  type MailRow,
  type Message,
  type Ticket,
  type TicketView,
} from "@scribant/ui";

import * as measure from "../measure.ts";
import { refusalText } from "../accounts.ts";
import {
  attachPasted,
  useAttachments,
  useAttaching,
  useHeld,
  withProgress,
  type ViewFile,
} from "../attachments.ts";
import { useDropTarget } from "../drops.ts";
import { useRemembered } from "../chat/hooks.ts";
import { objectLink } from "../chat/logic.ts";
import { describe } from "../errors.ts";
import type { AppCommand, AppCommands } from "../menu.ts";
import { usePlatform } from "../system/useIosShell.ts";
import { useLive } from "../useLive.ts";
import {
  Conversation,
  type ConversationActions,
  type ReadingState,
} from "./Conversation.tsx";
import { json, useCandidates, useMailEnvironment } from "./environment.ts";
import { isPlace, mailLocation, type MailLocation } from "./location.ts";
import { conversationBar } from "./bar.ts";
import { Quarantine } from "./Quarantine.tsx";
import type { FrontMessage } from "./windows.ts";
import {
  discussWith,
  forwarding,
  linkTo,
  useWriting,
  type Forwarded,
} from "./writing.ts";

/** Mail's item type (decision 0065). */
export const MAIL_ITEM = "coldline.mail.item";
/** A mailbox (decision 0065). */
export const MAILBOX = "coldline.mail.mailbox";

export interface MailAppProps {
  readonly account: AccountView;
  /** Tells the person something went wrong, in a banner. */
  readonly onError: (message: Message) => void;
  /** Opens a `coldline:` link, in whichever app shows what it names. */
  readonly onLink: (object: string) => void;
  /** Starts a Chat conversation with these people, its composer holding `body`. */
  readonly onDiscuss: (people: readonly string[], body: JsonValue) => void;
  /** The message window in front, whose conversation the menu bar's commands act on. */
  readonly front: FrontMessage | null;
  /** On iOS, shows an attached file in Docs' viewer over the app (decision 0151); null on the Mac. */
  readonly onViewFile: ViewFile;
}

/** Something Mail is asked to show from outside: a link, a notification. */
export interface MailOpener {
  open(object: string): void;
}

/** A conversation as the core has it now, read once: for acting on a row without opening it. */
async function conversationNow(
  account: string,
  conversation: string,
): Promise<MailConversationView> {
  const watched = await bridge.watch(account, {
    kind: "mailConversation",
    conversation,
  });
  await bridge.unwatch(account, watched.id);
  if (watched.result.kind !== "mailConversation")
    throw new Error("the core answered with something else");
  return watched.result.value;
}

/** A row's newest item. */
function newestOf(row: BridgeRow): string {
  return row.items.at(-1) ?? row.item;
}

/**
 * Mail for `account`: its title, its mailboxes for a narrow column's title panel, and its screen.
 * `opener` lets the rest of the app open mail in it.
 */
export function useMailApp(
  { account, onError, onLink, onDiscuss, front, onViewFile }: MailAppProps,
  opener: { current: MailOpener | null },
): AppView & { readonly commands: AppCommands } {
  const t = useStrings();
  // On iOS a conversation's actions are the system's bar's, not the page's toolbar (decision
  // 0146).
  const ios = usePlatform() === "ios";
  const me = account.user;
  const id = account.id;
  const fail = useCallback(
    (error: unknown) => onError(describe(error)),
    [onError],
  );

  const [chosenPlace, setPlace] = useRemembered<MailPlace | null>(
    `coldline.mail.${id}.place`,
    null,
    isPlace,
  );
  // The conversations chosen in the list (decision 0080); with one, it is open beside it.
  // How many times the person has chosen something in the list (decision 0131).
  const [choices, chose] = useReducer((n: number) => n + 1, 0);
  const [selection, setSelection] = useState<readonly string[]>([]);
  const open = selection.length === 1 ? (selection[0] ?? null) : null;
  const setOpen = useCallback(
    (conversation: string | null) =>
      setSelection(conversation === null ? [] : [conversation]),
    [],
  );
  const [settingsOpen, setSettingsOpen] = useState(false);
  // In iOS's stack (decision 0127): whether the mailboxes are in front, with no list over them.
  // Mail opens on its list, as Apple's Mail opens on the inbox.
  const [browsing, setBrowsing] = useState(false);
  // Whether the Quarantine is shown in place of the place chosen (decision 0100).
  const [quarantine, setQuarantine] = useState(false);
  // What the open conversation can be asked from the menu bar, and what the menu shows of it.
  const actions = useRef<ConversationActions | null>(null);
  const [reading, setReading] = useState<ReadingState | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);

  const directoryLive = useLive(id, { kind: "directory" });
  const directory: DirectoryView | null =
    directoryLive.state === "ready" ? directoryLive.value : null;
  const navLive = useLive(id, { kind: "mailNavigation" });
  const navigation: MailNavigationData | null =
    navLive.state === "ready" ? navLive.value : null;
  const own = navigation?.mailboxes.find((m) => m.own) ?? null;
  // What the person last chose, if it is still theirs, or else their Inbox.
  const place: MailPlace | null = (() => {
    if (chosenPlace?.kind === "drafts") return chosenPlace;
    if (
      chosenPlace !== null &&
      navigation?.mailboxes.some((m) => m.id === chosenPlace.mailbox) === true
    )
      return chosenPlace;
    return own === null
      ? null
      : { kind: "mailbox", mailbox: own.id, folder: { kind: "inbox" } };
  })();
  const mailbox =
    place?.kind === "mailbox"
      ? (navigation?.mailboxes.find((m) => m.id === place.mailbox) ?? null)
      : null;

  const listLive = useLive(
    id,
    quarantine
      ? { kind: "mailQuarantine" }
      : place?.kind === "mailbox"
        ? {
            kind: "mailList",
            mailbox: place.mailbox,
            folder: place.folder as bridge.MailFolder,
          }
        : null,
  );
  const rows: readonly BridgeRow[] | null =
    listLive.state === "ready" ? listLive.value.rows : null;
  const listError =
    listLive.state === "failed" ? t(describe(listLive.error)) : null;
  // In a support mailbox, which of its tickets the list shows (decision 0103); each mailbox
  // starts at all of them.
  const support =
    mailbox !== null && (mailbox.ticketKey ?? null) !== null && !quarantine;
  const [ticketChoice, setTicketChoice] = useState<{
    readonly box: string;
    readonly view: TicketView;
  } | null>(null);
  const ticketView: TicketView =
    support && ticketChoice?.box === mailbox.id ? ticketChoice.view : "all";
  const ticketed = useMemo(
    () =>
      (rows ?? []).map(
        (row): { readonly row: BridgeRow; readonly ticket: Ticket | null } => ({
          row,
          ticket: row.ticket === null ? null : ticketOf(row.ticket, row.claim),
        }),
      ),
    [rows],
  );
  const ticketCounts = useMemo(() => {
    const count = (view: TicketView): number =>
      ticketed.filter((r) => inTicketView(view, r.ticket, me)).length;
    return {
      all: count("all"),
      mine: count("mine"),
      new: count("new"),
      open: count("open"),
      waiting: count("waiting"),
      solved: count("solved"),
    };
  }, [ticketed, me]);
  const listRows =
    rows === null || !support
      ? rows
      : ticketed
          .filter((r) => inTicketView(ticketView, r.ticket, me))
          .map((r) => r.row);
  const draftsLive = useLive(id, { kind: "mailDrafts" });
  const drafts: readonly MailDraftView[] | null =
    draftsLive.state === "ready" ? draftsLive.value : null;
  // Timings (decision 0089): the place's list shown after it was chosen.
  const listShown =
    place?.kind === "mailbox" ? listLive.state === "ready" : drafts !== null;
  useEffect(() => {
    if (!listShown) return;
    measure.usable();
    if (chosenPlace !== null)
      measure.painted("switch-mailbox", JSON.stringify(chosenPlace));
  }, [listShown, chosenPlace]);
  const settingsLive = useLive(id, { kind: "mailSettings" });
  const settings = settingsLive.state === "ready" ? settingsLive.value : null;

  // Opening Mail makes the user's mailbox, the first time.
  const asked = useRef(false);
  useEffect(() => {
    if (navigation !== null && own === null && !asked.current) {
      asked.current = true;
      bridge.openMailbox(id).catch(fail);
    }
  }, [navigation, own, id, fail]);

  const environment = useMailEnvironment({
    account: id,
    me,
    directory,
    onLink,
    fail,
    onViewFile,
  });

  const candidates = useCandidates(directory, me);

  // Opening an item from a link, a notification or a search: its conversation, in a mailbox of
  // the user's. A mailbox opens at its Inbox.
  const openObject = useCallback(
    (object: string): void => {
      void (async () => {
        const found = await bridge.object(id, object);
        if (found?.typeName === MAILBOX) {
          setPlace({
            kind: "mailbox",
            mailbox: found.id,
            folder: { kind: "inbox" },
          });
          setOpen(null);
          setBrowsing(false);
          return;
        }
        if (found?.typeName !== MAIL_ITEM) return;
        const conversation =
          typeof found.body["conversation"] === "string"
            ? found.body["conversation"]
            : found.id;
        setOpen(conversation);
        setBrowsing(false);
      })().catch(fail);
    },
    [id, fail, setPlace, setOpen],
  );
  opener.current = { open: openObject };

  const choose = (next: MailPlace): void => {
    measure.begin("switch-mailbox", JSON.stringify(next));
    setQuarantine(false);
    setPlace(next);
    setOpen(null);
    setBrowsing(false);
  };
  const chooseQuarantine = (): void => {
    setQuarantine(true);
    setOpen(null);
    setBrowsing(false);
  };

  const { mine, begin, write, subjectWith, replyTo } = useWriting({
    account: id,
    me,
    navigation,
    settings,
    mailbox,
    fail,
  });

  // What the list's rows can have done to them (decision 0080): as the open conversation's own
  // actions do, to every item in each, in the mailbox the list is of.
  const trashList = place?.kind === "mailbox" && place.folder.kind === "trash";
  const fileRows = (
    rows: readonly BridgeRow[],
    box: string,
    folder: string,
  ): void => {
    bridge
      .fileMail(
        id,
        rows.flatMap((r) => r.items),
        box,
        folder,
      )
      .catch(fail);
  };
  const labelRows = (
    rows: readonly BridgeRow[],
    label: string,
    on: boolean,
  ): void => {
    // A label goes on the newest item, as the conversation puts it; it comes off every item.
    for (const item of rows.flatMap((r) => (on ? [newestOf(r)] : r.items)))
      bridge.labelMail(id, item, label, on).catch(fail);
  };
  const newestItem = async (row: BridgeRow): Promise<MailItemView | null> =>
    (await conversationNow(id, row.conversation)).items.at(-1) ?? null;
  const listActions: MailListActions | null =
    mailbox === null
      ? null
      : {
          onReply: (row, all) => {
            newestItem(row as BridgeRow)
              .then((item) => {
                if (item !== null)
                  begin({
                    title: t("mail-app-reply"),
                    id: null,
                    mail: replyTo(item, all),
                    sendAt: null,
                  });
              })
              .catch(fail);
          },
          onForward: (row) => {
            newestItem(row as BridgeRow)
              .then((item) => {
                if (item !== null) {
                  begin({
                    title: t("mail-app-forward"),
                    id: null,
                    mail: forwarding(
                      item as Forwarded,
                      mailbox.id,
                      subjectWith("fwd", item.subject),
                    ),
                    sendAt: null,
                  });
                }
              })
              .catch(fail);
          },
          // Reading marks every item read; unread, the newest, as the conversation does.
          onRead: (rows, read) => {
            // Unread marks the newest item someone else wrote: what the user wrote is always read.
            const items = (rows as readonly BridgeRow[]).flatMap((r) =>
              read ? r.items : r.received === null ? [] : [r.received],
            );
            bridge.markMailRead(id, items, read).catch(fail);
          },
          // A star goes on the newest item; it comes off every item.
          onStar: (rows, on) => {
            for (const item of (rows as readonly BridgeRow[]).flatMap((r) =>
              on ? [newestOf(r)] : r.items,
            ))
              bridge.starMail(id, item, on).catch(fail);
          },
          onMove: (rows, folder) =>
            fileRows(rows as readonly BridgeRow[], mailbox.id, folder),
          onLabel: (rows, label, on) =>
            labelRows(rows as readonly BridgeRow[], label, on),
          onDelete: (rows) =>
            fileRows(
              rows as readonly BridgeRow[],
              mailbox.id,
              trashList ? "deleted" : "trash",
            ),
        };
  // Rows dragged onto one of the user's own lists: moved there, or labelled.
  const dropOn = (
    conversations: readonly string[],
    target: MailPlace,
  ): void => {
    if (target.kind !== "mailbox" || own === null) return;
    const dragged = (rows ?? []).filter((r) =>
      conversations.includes(r.conversation),
    );
    if (dragged.length === 0) return;
    const folder = target.folder;
    if (folder.kind === "label") {
      labelRows(dragged, folder.id, true);
      return;
    }
    fileRows(
      dragged,
      own.id,
      folder.kind === "folder" ? folder.id : folder.kind,
    );
    if (selection.some((c) => conversations.includes(c))) setSelection([]);
  };

  // The Quarantine is offered while something is held, and while it is chosen.
  const held = navigation?.quarantined ?? 0;
  const navigator = (
    <MailNavFor
      navigation={navigation}
      place={place}
      onSelect={choose}
      onSame={() => setBrowsing(false)}
      onWrite={write}
      onSettings={() => setSettingsOpen(true)}
      onDrop={dropOn}
      {...(held > 0 || quarantine
        ? {
            quarantine: {
              count: held,
              chosen: quarantine,
              onSelect: chooseQuarantine,
            },
          }
        : {})}
    />
  );

  const placeName = (() => {
    if (quarantine) return t("mail-app-quarantine");
    if (place === null) return t("mail-app-name");
    if (place.kind === "drafts") return t("mail-app-drafts");
    const folder = place.folder;
    const own = mailbox?.own === true;
    const listName =
      folder.kind === "inbox"
        ? t("mail-app-inbox")
        : folder.kind === "sent"
          ? t("mail-app-sent")
          : folder.kind === "archive"
            ? t("mail-app-archive")
            : folder.kind === "trash"
              ? t("mail-app-trash")
              : folder.kind === "starred"
                ? t("mail-app-starred")
                : ([
                    ...(navigation?.folders ?? []),
                    ...(navigation?.labels ?? []),
                  ].find((f) => f.id === folder.id)?.name ?? "");
    if (own || mailbox === null) return listName;
    const box = mailboxName(mailbox, environment.person);
    return folder.kind === "inbox"
      ? box
      : t("mail-app-list-of", { list: listName, mailbox: box });
  })();

  // In Drafts, what is chosen is a draft, shown in the reading pane; it opens to write.
  const editDraft = (d: MailDraftView | MailDraft): void =>
    begin({
      title:
        d.mail.subject.trim() === "" ? t("mail-app-draft") : d.mail.subject,
      id: d.id,
      mail: d.mail as Composed,
      sendAt: d.sendAt,
    });
  const chosenDraft =
    place?.kind === "drafts" && selection.length === 1
      ? (drafts?.find((d) => d.id === selection[0]) ?? null)
      : null;

  const list =
    place?.kind === "drafts" && !quarantine ? (
      <DraftListPane
        drafts={drafts}
        selected={selection}
        onSelect={(chosen) => {
          chose();
          setSelection(chosen.map((d) => d.id));
        }}
        onOpen={editDraft}
        onDelete={(going) => {
          for (const d of going) bridge.clearMailDraft(id, d.id).catch(fail);
        }}
      />
    ) : listError !== null ? (
      <MailPlaceholder>
        {t("mail-app-list-failed", { detail: listError })}
      </MailPlaceholder>
    ) : (
      <MailListPane
        key={
          quarantine
            ? "quarantine"
            : place?.kind === "mailbox"
              ? `${place.mailbox}:${folderKey(place.folder)}`
              : "none"
        }
        title={placeName}
        rows={listRows as MailListRows}
        sent={
          !quarantine &&
          place?.kind === "mailbox" &&
          place.folder.kind === "sent"
        }
        selected={selection}
        onSelect={(chosen) => {
          chose();
          setSelection(chosen.map((r) => r.conversation));
        }}
        onOpen={(row) => {
          // Held mail is read only in the reading pane, as text.
          if (quarantine) return;
          bridge
            .openMailWindow(
              id,
              row.conversation,
              mailbox?.id ?? null,
              row.subject === "" ? t("mail-app-no-subject") : row.subject,
            )
            .catch(fail);
        }}
        {...(place?.kind === "mailbox" && !quarantine
          ? { list: place.folder }
          : {})}
        {...(listActions === null || quarantine
          ? {}
          : { actions: listActions })}
        folders={navigation?.folders ?? []}
        labels={navigation?.labels ?? []}
        draggable={mailbox?.own === true && !quarantine}
        {...(quarantine
          ? {
              filters: false,
              marks: (row: MailRow) => {
                const from = environment.person(row.from);
                return row.held === undefined || row.held === null ? null : (
                  <QuarantineMark
                    reason={quarantineReason(
                      row.held,
                      from.address ?? from.name,
                    )}
                  />
                );
              },
            }
          : {})}
        {...(support && mailbox !== null
          ? {
              picker: (
                <TicketViewPicker
                  view={ticketView}
                  onView={(view) => setTicketChoice({ box: mailbox.id, view })}
                  counts={ticketCounts}
                />
              ),
              marks: (row: MailRow) => {
                const ticket =
                  ticketed.find((r) => r.row.conversation === row.conversation)
                    ?.ticket ?? null;
                return ticket === null ? null : <TicketMarks ticket={ticket} />;
              },
            }
          : {})}
        {...(mailbox !== null &&
        !mailbox.own &&
        place?.kind === "mailbox" &&
        !quarantine
          ? {
              folder: place.folder,
              onFolder: (folder: MailFolder) =>
                choose({ kind: "mailbox", mailbox: mailbox.id, folder }),
            }
          : {})}
        more={
          !quarantine &&
          listLive.state === "ready" &&
          !listLive.value.atStart &&
          navigation?.container !== null
        }
        loadingMore={loadingOlder}
        onMore={() => {
          const container = navigation?.container ?? null;
          if (container === null) return;
          setLoadingOlder(true);
          bridge
            .loadOlder(id, container)
            .catch(fail)
            .finally(() => setLoadingOlder(false));
        }}
        refusal={(row) =>
          row.refused === null
            ? ""
            : t(refusalText((row.refused as bridge.RefusedPost).refusal))
        }
      />
    );

  const reader = quarantine ? (
    open === null ? (
      <MailPlaceholder>
        {selection.length > 1
          ? t("mail-app-selected", { count: selection.length })
          : t("mail-app-choose")}
      </MailPlaceholder>
    ) : (
      <Quarantine
        key={open}
        account={id}
        item={open}
        onDone={() => setOpen(null)}
        onFail={fail}
      />
    )
  ) : chosenDraft !== null ? (
    <MailDraftPreview
      key={chosenDraft.id}
      draft={chosenDraft as MailDraft}
      onEdit={() => editDraft(chosenDraft)}
      onBack={() => setOpen(null)}
    />
  ) : open === null || place?.kind === "drafts" ? (
    <MailPlaceholder>
      {selection.length > 1
        ? t(
            place?.kind === "drafts"
              ? "mail-app-drafts-selected"
              : "mail-app-selected",
            { count: selection.length },
          )
        : t(
            navigation === null
              ? "mail-app-loading"
              : place?.kind === "drafts"
                ? "mail-app-choose-draft"
                : "mail-app-choose",
          )}
    </MailPlaceholder>
  ) : (
    <Conversation
      key={open}
      account={id}
      conversation={open}
      mailbox={mailbox}
      own={own}
      navigation={navigation}
      trusted={settings?.images ?? []}
      mine={mine}
      onReplyTo={replyTo}
      onWrite={begin}
      actions={actions}
      onReading={setReading}
      toolbar={!ios}
      subjectWith={subjectWith}
      onClose={() => setOpen(null)}
      onDiscuss={(item) =>
        onDiscuss(
          discussWith(item, directory, me),
          linkTo(
            item,
            item.subject === "" ? t("mail-app-no-subject") : item.subject,
          ),
        )
      }
      onFail={fail}
    />
  );

  const isReading =
    place?.kind === "drafts" && !quarantine
      ? chosenDraft !== null
      : open !== null;
  const settingsSheet = (
    <MailSettingsSheet
      isOpen={settingsOpen}
      onOpenChange={setSettingsOpen}
      settings={settings}
      mailboxes={navigation?.mailboxes ?? []}
      folders={navigation?.folders ?? []}
      labels={navigation?.labels ?? []}
      candidates={candidates}
      on={{
        onSignature: (box, body) =>
          bridge
            .setMailSignature(id, box, body === null ? null : json(body))
            .catch(fail),
        onTemplate: (template, name, subject, body) =>
          bridge
            .saveMailTemplate(
              id,
              template,
              name,
              subject,
              body === null ? null : json(body),
            )
            .then(() => undefined, fail),
        onDeleteTemplate: (template) =>
          bridge.deleteMailTemplate(id, template).catch(fail),
        onRule: (rule) =>
          bridge
            .saveMailRule(id, { ...rule, from: [...rule.from] })
            .then(() => undefined, fail),
        onDeleteRule: (rule) => bridge.deleteMailRule(id, rule).catch(fail),
        onAway: (away) =>
          bridge
            .setMailAway(
              id,
              away === null
                ? null
                : {
                    ...away,
                    body:
                      away.body === null
                        ? null
                        : (away.body as Record<string, unknown>),
                  },
            )
            .catch(fail),
        onForwarding: (to) => bridge.setMailForwarding(id, [...to]).catch(fail),
        onTag: (kind, tag, name) =>
          bridge.saveMailTag(id, kind, tag, name).then(() => undefined, fail),
        onDeleteTag: (kind, tag) =>
          bridge.deleteMailTag(id, kind, tag).catch(fail),
        onDelegate: (delegate, on) => {
          if (own !== null)
            bridge.setMailDelegate(id, own.id, delegate, on).catch(fail);
        },
      }}
    />
  );
  const content = (
    <ChatEnvironmentProvider value={environment}>
      <MailLayout
        nav={navigator}
        list={list}
        reader={reader}
        reading={isReading}
      />
      {settingsSheet}
    </ChatEnvironmentProvider>
  );

  // In iOS's stack (decision 0127): the mailboxes; a list over them; and over that, what is
  // open in it. Another list or conversation is a screen of its own.
  const within = (node: ReactNode): ReactNode => (
    <ChatEnvironmentProvider value={environment}>
      {node}
    </ChatEnvironmentProvider>
  );
  const listKey = quarantine
    ? "quarantine"
    : place === null
      ? "none"
      : place.kind === "drafts"
        ? "drafts"
        : `${place.mailbox}.${folderKey(place.folder)}`;
  const openTitle =
    chosenDraft !== null
      ? chosenDraft.mail.subject
      : (rows?.find((r) => r.conversation === open)?.subject ?? "");
  // An open conversation's actions in iOS's bar (decision 0146), done by the conversation.
  const act = (run: (a: ConversationActions) => void): void => {
    if (actions.current !== null) run(actions.current);
  };

  const levels: AppLevel[] = [
    {
      id: "places",
      title: t("mail-app-mailboxes"),
      content: within(navigator),
    },
  ];
  // What is chosen stays a level after the mailboxes are gone back to: in two columns it is
  // beside them (decision 0128). In one, going back to them leaves it.
  if (!browsing && navigation !== null) {
    levels.push({
      id: `list.${listKey}`,
      title: placeName,
      content: within(list),
    });
  }
  if (isReading && navigation !== null) {
    levels.push({
      id: `item.${chosenDraft?.id ?? open ?? ""}`,
      title: openTitle.trim() === "" ? t("mail-app-no-subject") : openTitle,
      content: within(reader),
      task: true,
      ...(ios && chosenDraft === null ? conversationBar(reading, navigation, t, act) : {}),
    });
  }

  // Where Mail is, for the other page of two columns to follow (decision 0128): the place, and
  // what is chosen in it.
  const location = JSON.stringify({
    place: chosenPlace,
    quarantine,
    browsing,
    selection,
  } satisfies MailLocation);
  const go = useCallback(
    (to: string) => {
      const where = mailLocation(to);
      if (where === null) return;
      setPlace(where.place);
      setQuarantine(where.quarantine);
      setBrowsing(where.browsing);
      setSelection(where.selection);
    },
    [setPlace],
  );

  // The menu bar's commands (decision 0074), with Apple Mail's shortcuts. While a message
  // window is in front they show its conversation, and it acts on them itself.
  const shownReading =
    front !== null ? front.reading : open !== null ? reading : null;
  const can = shownReading !== null;
  const conversationCommand = (
    id: string,
    label: string,
    shortcut: string,
    run: (a: ConversationActions) => void,
    enabled = can,
  ): AppCommand => ({
    id,
    label,
    shortcut,
    enabled,
    run: () => {
      if (actions.current !== null) run(actions.current);
    },
  });
  const commands: AppCommands = {
    file: [
      {
        id: "new",
        label: t("mail-command-new"),
        shortcut: "Meta+N",
        enabled: navigation !== null,
        run: write,
      },
    ],
    menu: {
      label: t("mail-menu-message"),
      items: [
        conversationCommand("reply", t("mail-command-reply"), "Meta+R", (a) =>
          a.reply(false),
        ),
        conversationCommand(
          "reply-all",
          t("mail-command-reply-all"),
          "Shift+Meta+R",
          (a) => a.reply(true),
        ),
        conversationCommand(
          "forward",
          t("mail-command-forward"),
          "Shift+Meta+F",
          (a) => a.forward(),
        ),
        null,
        conversationCommand(
          "archive",
          t("mail-command-archive"),
          "Control+Meta+A",
          (a) => a.archive(),
          can && shownReading.archivable,
        ),
        conversationCommand(
          "unread",
          t("mail-command-mark-unread"),
          "Shift+Meta+U",
          (a) => a.markUnread(),
        ),
        conversationCommand(
          "star",
          t(
            shownReading?.starred === true
              ? "mail-command-unstar"
              : "mail-command-star",
          ),
          "Shift+Meta+L",
          (a) => a.star(),
        ),
      ],
    },
  };

  return {
    title: placeName,
    navigator: (
      <ChatEnvironmentProvider value={environment}>
        {navigator}
      </ChatEnvironmentProvider>
    ),
    content,
    levels: {
      levels,
      back: (depth, keepsChosen) => {
        if (depth < 3 && !keepsChosen) setSelection([]);
        if (depth < 2) setBrowsing(true);
      },
      around: within(settingsSheet),
      location,
      go,
      nothing: t("mail-app-choose"),
      chosen: choices,
      // A new mail is written in a sheet of the system's (decision 0129).
      ...(navigation !== null
        ? {
            create: {
              title: t("mail-command-new"),
              kind: "compose" as const,
              run: write,
            },
          }
        : {}),
    },
    commands,
  };
}

type MailListRows = Parameters<typeof MailListPane>[0]["rows"];

interface MailNavForProps {
  readonly navigation: MailNavigationData | null;
  readonly place: MailPlace | null;
  readonly onSelect: (place: MailPlace) => void;
  /** The place already chosen was chosen again: in iOS's stack, its list comes in front. */
  readonly onSame: () => void;
  readonly onWrite: () => void;
  readonly onSettings: () => void;
  readonly onDrop: (conversations: readonly string[], place: MailPlace) => void;
  readonly quarantine?: {
    readonly count: number;
    readonly chosen: boolean;
    readonly onSelect: () => void;
  };
}

/** The mailboxes, which close the column's title panel once something is chosen there. */
function MailNavFor({
  navigation,
  place,
  onSelect,
  onSame,
  onWrite,
  onSettings,
  onDrop,
  quarantine,
}: MailNavForProps): ReactNode {
  const t = useStrings();
  const { closeNavigator } = useColumn();
  if (navigation === null)
    return <MailPlaceholder>{t("mail-app-loading")}</MailPlaceholder>;
  return (
    <MailNav
      navigation={navigation}
      place={place}
      onSelect={(next) => {
        if (samePlace(next, place)) onSame();
        else onSelect(next);
        closeNavigator();
      }}
      onWrite={() => {
        onWrite();
        closeNavigator();
      }}
      onSettings={() => {
        onSettings();
        closeNavigator();
      }}
      onDrop={onDrop}
      {...(quarantine === undefined
        ? {}
        : {
            quarantine: {
              ...quarantine,
              onSelect: () => {
                quarantine.onSelect();
                closeNavigator();
              },
            },
          })}
    />
  );
}
