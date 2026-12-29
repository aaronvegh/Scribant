/**
 * Issues in the shell (spec 8.11, decision 0104): a list's views, milestones and components, its
 * issues as a table or a board, and the issue chosen, through the core's live queries and
 * calls. The components are `@scribant/ui`'s; this is where they meet the bridge.
 *
 * `useIssuesApp` keeps Issues' state above the shell, which asks every app for its title and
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
import { useLooking } from "../looking.ts";
import type {
  AccountView,
  AttachmentView,
  DirectoryView,
  IssueListEntry,
  IssueView as BridgeIssue,
  JsonValue,
  OutboxEntryView,
} from "@scribant/bridge";
import {
  ChatEnvironmentProvider,
  IssueBoard,
  IssueCommentBox,
  IssueDetail,
  IssueFilters,
  IssueListPane,
  IssueListSheet,
  IssueNav,
  IssuesEmpty,
  IssueSheet,
  IssuesLayout,
  IssueTable,
  isIssueDone,
  issueFilter,
  issueHistoryEvents,
  issuesEmptyWords,
  issuePlaceKey,
  issuePlaceName,
  issuePlaceOf,
  NO_ISSUE_FILTER,
  useChat,
  useColumn,
  useStrings,
  type AppLevel,
  type AppMenuItem,
  type AppView,
  type IssueCommentShown,
  type IssueFiles,
  type IssueFilterChoice,
  type IssueHistoryState,
  type IssueLayoutKind,
  type IssueListWritten,
  type IssuePlace,
  type IssueReports,
  type IssueSummary,
  type IssueWritten,
  type Message,
  type MilestoneWritten,
} from "@scribant/ui";

import { refusalText } from "../accounts.ts";
import {
  attachPasted,
  useAttachments,
  useAttaching,
  withProgress,
  type Attachments,
  type ViewFile,
} from "../attachments.ts";
import { useVerbs, useRemembered } from "../chat/hooks.ts";
import { issuesLocation, type IssuesLocation } from "./location.ts";
import { mentionCandidates, objectLink } from "../chat/logic.ts";
import { useDropTarget } from "../drops.ts";
import { describe } from "../errors.ts";
import { json, useMailEnvironment } from "../mail/environment.ts";
import type { AppCommands } from "../menu.ts";
import { usePlatform } from "../system/useIosShell.ts";
import { useLive } from "../useLive.ts";

/** Issues' types (decision 0104). */
export const ISSUE = "coldline.issues.issue";
export const ISSUE_COMMENT = "coldline.issues.comment";
export const ISSUE_LIST = "coldline.issues.list";
export const MILESTONE = "coldline.issues.milestone";

export interface IssuesAppProps {
  readonly account: AccountView;
  /** Tells the person something went wrong, in a banner. */
  readonly onError: (message: Message) => void;
  /** Opens a `coldline:` link, in whichever app shows what it names. */
  readonly onLink: (object: string) => void;
  /** Starts a Chat conversation with these people, its composer holding `body`. */
  readonly onDiscuss: (people: readonly string[], body: JsonValue) => void;
  /** On iOS, shows an attached file in Docs' viewer over the app (decision 0151); null on the Mac. */
  readonly onViewFile: ViewFile;
}

/** Something Issues is asked to show from outside: a link, a notification, a search result. */
export interface IssuesOpener {
  /** Opens an issue, a comment's issue, or a list. */
  open(object: string, typeName: string, parent: string | null): void;
}

function isText(value: unknown): value is string {
  return typeof value === "string";
}

function isLayout(value: unknown): value is IssueLayoutKind {
  return value === "list" || value === "board";
}

/** The people an issue may be assigned to: the org's active people, by name. */
function assignable(
  directory: DirectoryView | null,
): readonly { readonly id: string; readonly name: string }[] {
  return (directory?.people ?? [])
    .filter((p) => p.active)
    .map((p) => ({ id: p.id, name: p.name }));
}

/** A link to an issue, for Chat: "BUG-142: Sync stalls after the Mac wakes". */
function linkTo(issue: IssueSummary): JsonValue {
  return {
    type: "doc",
    content: [
      {
        type: "paragraph",
        content: [
          {
            type: "text",
            text: `${issue.key}: ${issue.title}`,
            marks: [{ type: "link", attrs: { href: objectLink(issue.id) } }],
          },
        ],
      },
    ],
  };
}

/** The outbox's refused change to `object`, to discard it. */
function refusedChange(
  outbox: readonly OutboxEntryView[],
  object: string,
): string | null {
  return (
    outbox.find((e) => e.object === object && e.status !== "pending")?.id ??
    null
  );
}

/**
 * Issues for `account`: its title, its places for a narrow column's title panel, and its
 * screen. `opener` lets the rest of the app open issues in it.
 */
export function useIssuesApp(
  { account, onError, onLink, onDiscuss, onViewFile }: IssuesAppProps,
  opener: { current: IssuesOpener | null },
): AppView & { readonly commands: AppCommands } {
  const t = useStrings();
  const me = account.user;
  const ios = usePlatform() === "ios";
  const id = account.id;
  const fail = useCallback(
    (error: unknown) => onError(describe(error)),
    [onError],
  );
  const connection = account.connection.kind;
  const online = connection === "live" || connection === "catchingUp";

  const [chosenList, setChosenList] = useRemembered<string>(
    `coldline.issues.${id}.list`,
    "",
    isText,
  );
  const [placeKey, setPlaceKey] = useRemembered<string>(
    `coldline.issues.${id}.place`,
    "view:open",
    isText,
  );
  const [layout, setLayout] = useRemembered<IssueLayoutKind>(
    `coldline.issues.${id}.layout`,
    "list",
    isLayout,
  );
  const [choice, setChoice] = useState<IssueFilterChoice>(NO_ISSUE_FILTER);
  // How many times the person has chosen something in the list (decision 0131).
  const [choices, chose] = useReducer((n: number) => n + 1, 0);
  const [chosen, setChosen] = useState<string | null>(null);
  // In iOS's stack (decision 0127): whether the lists and views are in front, with no list of
  // issues over them. Issues opens on them.
  const [browsing, setBrowsing] = useState(true);
  const [filing, setFiling] = useState(false);
  const [editingIssue, setEditingIssue] = useState(false);
  const [listSheet, setListSheet] = useState<"new" | "edit" | null>(null);
  const [editingComment, setEditingComment] = useState<string | null>(null);
  // An issue opened from outside: once it is known, its list is shown.
  const following = useRef<string | null>(null);

  const directoryLive = useLive(id, { kind: "directory" });
  const directory: DirectoryView | null =
    directoryLive.state === "ready" ? directoryLive.value : null;
  const navLive = useLive(id, { kind: "issuesNavigation" });
  const navigation = navLive.state === "ready" ? navLive.value : null;
  const lists = navigation?.lists ?? [];
  // The list last chosen, if it is still there, or else the first.
  const list: IssueListEntry | null =
    lists.find((l) => l.id === chosenList) ?? lists[0] ?? null;
  const place: IssuePlace = (() => {
    const found = issuePlaceOf(placeKey);
    if (found === null) return { kind: "view", view: "open" };
    // A milestone or component of another list, or one gone, gives way to All open.
    if (
      found.kind === "milestone" &&
      list?.milestones.some((m) => m.id === found.id) !== true
    )
      return { kind: "view", view: "open" };
    if (
      found.kind === "component" &&
      list?.components.includes(found.name) !== true
    )
      return { kind: "view", view: "open" };
    return found;
  })();

  const filter = issueFilter(place, choice);
  const issuesLive = useLive(
    id,
    list === null ? null : { kind: "issueList", list: list.id, filter },
    `issues-${list?.id ?? ""}`,
  );
  const shown: readonly IssueSummary[] =
    issuesLive.state === "ready" ? issuesLive.value.issues : [];
  const issueLive = useLive(
    id,
    chosen === null ? null : { kind: "issue", issue: chosen },
  );
  const open: BridgeIssue | null =
    issueLive.state === "ready" ? issueLive.value : null;
  // The issue open while the person looks is read: their notifications about it and its
  // comments are marked read, again as it changes (decision 0145).
  const looking = useLooking();
  const openVersion = open?.issue.version ?? null;
  useEffect(() => {
    if (!looking || chosen === null || openVersion === null) return;
    bridge.readNotificationsUnder(id, chosen).catch(fail);
  }, [looking, chosen, openVersion, id, fail]);
  const outboxLive = useLive(id, { kind: "outbox" });
  const outbox = outboxLive.state === "ready" ? outboxLive.value : [];

  const issueVerbs = useVerbs(
    id,
    chosen,
    `${String(open?.issue.version ?? 0)}-${connection}`,
  );
  const listVerbs = useVerbs(
    id,
    list?.id ?? null,
    `${String(list?.version ?? 0)}-${connection}`,
  );
  // Not known yet, everything is offered, and the server refuses what it must.
  const mayEdit = issueVerbs === null || issueVerbs.has("edit");
  const mayComment = issueVerbs === null || issueVerbs.has("comment");
  const mayEditList =
    list !== null && (listVerbs === null || listVerbs.has("edit"));
  const mayMakeList = (navigation?.spaces.length ?? 0) > 0;

  const environment = useMailEnvironment({
    account: id,
    me,
    directory,
    onLink,
    fail,
    onViewFile,
  });
  const mentions = useCallback(
    (query: string) => mentionCandidates(directory, query, me, false),
    [directory, me],
  );
  const people = useMemo(() => assignable(directory), [directory]);
  const uploads = useAttaching(id);

  // An issue opened from outside shows its list once it is known.
  useEffect(() => {
    if (open !== null && following.current === open.issue.id) {
      following.current = null;
      if (open.issue.list !== list?.id) setChosenList(open.issue.list);
    }
  }, [open, list?.id, setChosenList]);

  opener.current = {
    open: (object, typeName, parent) => {
      setBrowsing(false);
      if (typeName === ISSUE_LIST) {
        setChosenList(object);
        setPlaceKey("view:open");
        return;
      }
      const issue = typeName === ISSUE_COMMENT ? parent : object;
      if (issue === null) return;
      following.current = issue;
      setEditingComment(null);
      setChosen(issue);
    },
  };

  // Its history, from the server: asked again as the issue changes.
  const [history, setHistory] = useState<{
    readonly issue: string;
    readonly state: IssueHistoryState;
  } | null>(null);
  const version = open?.issue.version ?? null;
  useEffect(() => {
    if (chosen === null || version === null) return;
    if (!online) {
      setHistory({ issue: chosen, state: { kind: "offline" } });
      return;
    }
    let live = true;
    bridge
      .issueHistory(id, chosen)
      .then((changes) => {
        if (live)
          setHistory({
            issue: chosen,
            state: { kind: "shown", events: issueHistoryEvents(changes) },
          });
      })
      .catch((error: unknown) => {
        console.debug("an issue's history is not known", error);
        if (live) setHistory({ issue: chosen, state: { kind: "offline" } });
      });
    return () => {
      live = false;
    };
  }, [id, chosen, version, online]);
  const historyShown: IssueHistoryState =
    history !== null && history.issue === chosen
      ? history.state
      : { kind: "loading" };

  const select = useCallback(
    (next: IssuePlace) => {
      setPlaceKey(issuePlaceKey(next));
      setChoice(NO_ISSUE_FILTER);
      setBrowsing(false);
    },
    [setPlaceKey],
  );
  const chooseList = useCallback(
    (next: string) => {
      setChosenList(next);
      setPlaceKey("view:open");
      setChoice(NO_ISSUE_FILTER);
      setChosen(null);
      setBrowsing(false);
    },
    [setChosenList, setPlaceKey],
  );

  const change = useCallback(
    (issue: string, changes: Record<string, JsonValue>) => {
      bridge.updateIssue(id, issue, changes).catch(fail);
    },
    [id, fail],
  );

  const fileIssue = (
    into: IssueListEntry,
    written: IssueWritten,
    files: readonly string[],
  ): void => {
    const fields: Record<string, JsonValue> = { title: written.title };
    if (written.description !== null)
      fields["description"] = json(written.description);
    if (written.component !== null) fields["component"] = written.component;
    if (place.kind === "milestone") fields["milestone"] = place.id;
    if (files.length > 0) fields["attachments"] = [...files];
    bridge
      .fileIssue(id, into.id, fields)
      .then((issue) => setChosen(issue))
      .catch(fail);
  };

  const saveList = (
    written: IssueListWritten,
    milestones: readonly MilestoneWritten[],
  ): void => {
    if (list === null) return;
    const changes: Record<string, JsonValue> = {};
    if (written.name !== list.name) changes["name"] = written.name;
    if (written.key !== list.key) changes["key"] = written.key;
    if (written.description !== list.description)
      changes["description"] = written.description;
    if (JSON.stringify(written.components) !== JSON.stringify(list.components))
      changes["components"] = [...written.components];
    if (Object.keys(changes).length > 0)
      bridge.updateIssueList(id, list.id, changes).catch(fail);
    for (const m of milestones) {
      if (m.id === null) {
        bridge.createMilestone(id, list.id, m.name, m.due).catch(fail);
      } else {
        bridge
          .updateMilestone(id, m.id, {
            name: m.name,
            due: m.due,
            closed: m.closed,
          })
          .catch(fail);
      }
    }
  };

  const createList = (space: string, written: IssueListWritten): void => {
    bridge
      .createIssueList(
        id,
        space,
        written.name,
        written.key,
        written.description,
        [...written.components],
      )
      .then((made) => chooseList(made))
      .catch(fail);
  };

  const discuss = (issue: IssueSummary): void => {
    const with_ = [...new Set([issue.reporter, issue.assignee])].filter(
      (p): p is string => p !== null && p !== me,
    );
    onDiscuss(with_, linkTo(issue));
  };

  const placeName =
    list === null ? t("issues-app-name") : issuePlaceName(t, place, list);
  const empty = issuesEmptyWords(t, place, choice.text.trim() !== "");
  const milestone =
    place.kind === "milestone"
      ? list?.milestones.find((m) => m.id === place.id)
      : undefined;

  const navigator =
    list === null ? null : (
      <IssueNavFor
        lists={lists}
        list={list}
        onList={chooseList}
        place={place}
        onSelect={select}
        onFile={() => setFiling(true)}
        {...(mayMakeList ? { onNewList: () => setListSheet("new") } : {})}
        {...(mayEditList ? { onEditList: () => setListSheet("edit") } : {})}
      />
    );

  const refused = open?.issue.refused ?? null;
  const refusedId =
    open === null || refused === null
      ? null
      : refusedChange(outbox, open.issue.id);

  const detail =
    open === null || list === null ? null : (
      <OpenIssue
        key={open.issue.id}
        account={id}
        view={open}
        list={lists.find((l) => l.id === open.issue.list) ?? list}
        history={historyShown}
        people={people}
        mayEdit={mayEdit}
        mayComment={mayComment}
        uploads={uploads}
        mentions={mentions}
        editingComment={editingComment}
        onEditingComment={setEditingComment}
        onLink={onLink}
        fail={fail}
        // In iOS's stack its actions are the bar's "…" (decision 0139).
        actions={!ios}
        on={{
          onStatus: (status) => {
            bridge.setIssueStatus(id, open.issue.id, status).catch(fail);
          },
          onSeverity: (severity) => change(open.issue.id, { severity }),
          onComponent: (component) => change(open.issue.id, { component }),
          onMilestone: (m) => change(open.issue.id, { milestone: m }),
          onAssign: (person) => change(open.issue.id, { assignee: person }),
          onEdit: () => setEditingIssue(true),
          onDiscuss: () => discuss(open.issue),
          onEditComment: (comment) => setEditingComment(comment.id),
          onDeleteComment: (comment) => {
            bridge.deleteIssueComment(id, comment.id).catch(fail);
          },
          onBack: () => setChosen(null),
        }}
        {...(refused === null
          ? {}
          : {
              refusal: {
                text: t(refusalText(refused)),
                onDiscard: () => {
                  if (refusedId !== null)
                    bridge.discard(id, refusedId).catch(fail);
                  setChosen(null);
                },
              },
            })}
      />
    );

  const sheets = (
    <>
      {filing && list !== null && (
        <FileSheet
          account={id}
          list={list}
          component={place.kind === "component" ? place.name : null}
          uploads={uploads}
          mentions={mentions}
          fail={fail}
          onClose={() => setFiling(false)}
          onFile={(written, files) => fileIssue(list, written, files)}
        />
      )}
      {editingIssue && open !== null && list !== null && (
        <EditSheet
          account={id}
          view={open}
          list={list}
          uploads={uploads}
          mentions={mentions}
          fail={fail}
          onClose={() => setEditingIssue(false)}
          onSave={(written, files) => {
            const changes: Record<string, JsonValue> = {};
            if (written.title !== open.issue.title)
              changes["title"] = written.title;
            if (
              JSON.stringify(written.description) !==
              JSON.stringify(open.description ?? null)
            )
              changes["description"] =
                written.description === null ? null : json(written.description);
            const before = open.attachments.map((a) => a.id);
            if (JSON.stringify(files) !== JSON.stringify(before))
              changes["attachments"] = [...files];
            if (Object.keys(changes).length > 0) change(open.issue.id, changes);
          }}
        />
      )}
      {listSheet !== null && (
        <IssueListSheet
          isOpen
          onOpenChange={(isOpen) => {
            if (!isOpen) setListSheet(null);
          }}
          spaces={navigation?.spaces ?? []}
          {...(listSheet === "edit" && list !== null ? { list } : {})}
          onCreate={createList}
          onSave={saveList}
        />
      )}
    </>
  );

  const listPane =
    list === null ? null : (
      <IssueListPane
        title={placeName}
        layout={layout}
        onLayout={setLayout}
        search={choice.text}
        onSearch={(text) => setChoice((c) => ({ ...c, text }))}
        {...(milestone === undefined ? {} : { milestone })}
        filters={
          <IssueFilters
            place={place}
            list={list}
            choice={choice}
            onChange={setChoice}
          />
        }
      >
        {layout === "board" ? (
          <IssueBoard
            issues={shown}
            selected={chosen}
            onSelect={(i) => {
              chose();
              setChosen(i.id);
            }}
          />
        ) : (
          <IssueTable
            issues={shown}
            selected={chosen}
            onSelect={(i) => {
              chose();
              setChosen(i.id);
            }}
            empty={issuesLive.state === "ready" ? empty : ""}
          />
        )}
      </IssueListPane>
    );
  const content = (
    <ChatEnvironmentProvider value={environment}>
      {navLive.state !== "ready" ? (
        <div className="cl-issues-start" />
      ) : list === null ? (
        <IssuesEmpty
          {...(mayMakeList ? { onNewList: () => setListSheet("new") } : {})}
        />
      ) : (
        <IssuesLayout
          nav={navigator}
          list={listPane}
          detail={detail}
          reading={chosen !== null}
        />
      )}
      {sheets}
    </ChatEnvironmentProvider>
  );

  // In iOS's stack an issue's actions are its bar's "…", as the page draws them on the Mac:
  // Mark Fixed, or Reopen once done, Assign to Me, Edit and Discuss in Chat (decision 0139).
  const issueMenu: AppMenuItem[] = [];
  if (open !== null) {
    const issue = open.issue;
    const done = isIssueDone(issue.status);
    if (mayEdit && !done && issue.status !== "triage") {
      issueMenu.push({
        id: "fixed",
        title: t("issues-app-command-fixed"),
        run: () => {
          bridge.setIssueStatus(id, issue.id, "fixed").catch(fail);
        },
      });
    }
    if (mayEdit && done) {
      issueMenu.push({
        id: "reopen",
        title: t("issues-app-command-reopen"),
        run: () => {
          bridge.setIssueStatus(id, issue.id, "open").catch(fail);
        },
      });
    }
    if (mayEdit && issue.assignee !== me && !done) {
      issueMenu.push({
        id: "take",
        title: t("issues-app-command-take"),
        run: () => change(issue.id, { assignee: me }),
      });
    }
    if (mayEdit) {
      issueMenu.push({
        id: "edit",
        title: t("issues-app-command-edit"),
        run: () => setEditingIssue(true),
      });
    }
    issueMenu.push({
      id: "discuss",
      title: t("issues-app-command-discuss"),
      run: () => discuss(issue),
    });
  }

  // In iOS's stack (decision 0127): the lists and views; the issues of one over them; and over
  // that, an issue. Another place or issue is a screen of its own. With no list yet, Issues is
  // one screen, which offers to make one.
  const within = (node: ReactNode): ReactNode => (
    <ChatEnvironmentProvider value={environment}>
      {node}
    </ChatEnvironmentProvider>
  );
  const levels: AppLevel[] =
    navigator === null || list === null
      ? [
          {
            id: "start",
            title: t("issues-app-name"),
            content: within(
              navLive.state !== "ready" ? (
                <div className="cl-issues-start" />
              ) : (
                <IssuesEmpty
                  {...(mayMakeList
                    ? { onNewList: () => setListSheet("new") }
                    : {})}
                />
              ),
            ),
          },
        ]
      : [
          {
            id: "places",
            title: t("issues-app-name"),
            content: within(navigator),
          },
        ];
  // What is chosen stays a level after the places are gone back to: in two columns it is
  // beside them (decision 0128). In one, going back to them leaves it.
  if (!browsing && listPane !== null && list !== null) {
    levels.push({
      id: `list.${list.id}.${placeKey}`,
      title: placeName,
      content: within(listPane),
    });
  }
  if (list !== null && chosen !== null && detail !== null) {
    levels.push({
      id: `item.${chosen}`,
      title: open === null ? "" : open.issue.key,
      content: within(detail),
      task: true,
      menu: issueMenu,
    });
  }

  // Where Issues is, for the other page of two columns to follow (decision 0128).
  const location = JSON.stringify({
    list: chosenList,
    place: placeKey,
    chosen,
    browsing,
  } satisfies IssuesLocation);
  const go = useCallback(
    (to: string) => {
      const where = issuesLocation(to);
      if (where === null) return;
      setChosenList(where.list);
      setPlaceKey(where.place);
      setChosen(where.chosen);
      setBrowsing(where.browsing);
    },
    [setChosenList, setPlaceKey],
  );

  const commands: AppCommands = {
    file: [
      {
        id: "new-issue",
        label: t("issues-app-command-new"),
        shortcut: "Meta+N",
        enabled: list !== null,
        run: () => setFiling(true),
      },
      {
        id: "new-list",
        label: t("issues-app-command-new-list"),
        shortcut: null,
        enabled: mayMakeList,
        run: () => setListSheet("new"),
      },
    ],
    menu: {
      label: t("issues-app-menu"),
      items: [
        {
          id: "take",
          label: t("issues-app-command-take"),
          shortcut: "Shift+Meta+A",
          enabled: open !== null && mayEdit && open.issue.assignee !== me,
          run: () => open !== null && change(open.issue.id, { assignee: me }),
        },
        {
          id: "fixed",
          label: t("issues-app-command-fixed"),
          shortcut: "Shift+Meta+F",
          enabled: open !== null && mayEdit && open.issue.status !== "fixed",
          run: () => {
            if (open !== null)
              bridge.setIssueStatus(id, open.issue.id, "fixed").catch(fail);
          },
        },
        {
          id: "discuss",
          label: t("issues-app-command-discuss"),
          shortcut: "Shift+Meta+D",
          enabled: open !== null,
          run: () => open !== null && discuss(open.issue),
        },
        {
          id: "edit",
          label: t("issues-app-command-edit"),
          shortcut: "Meta+E",
          enabled: open !== null && mayEdit,
          run: () => setEditingIssue(true),
        },
        null,
        {
          id: "layout",
          label: t(
            layout === "board"
              ? "issues-app-command-as-list"
              : "issues-app-command-as-board",
          ),
          shortcut: "Shift+Meta+B",
          enabled: list !== null,
          run: () => setLayout(layout === "board" ? "list" : "board"),
        },
        {
          id: "edit-list",
          label: t("issues-app-command-edit-list"),
          shortcut: null,
          enabled: mayEditList,
          run: () => setListSheet("edit"),
        },
      ],
    },
  };

  return {
    title: placeName,
    ...(navigator === null
      ? {}
      : {
          navigator: (
            <ChatEnvironmentProvider value={environment}>
              {navigator}
            </ChatEnvironmentProvider>
          ),
        }),
    content,
    levels: {
      levels,
      back: (depth, keepsChosen) => {
        if (depth < 3 && !keepsChosen) setChosen(null);
        if (depth < 2) setBrowsing(true);
      },
      around: within(sheets),
      location,
      go,
      nothing: t("issues-app-choose"),
      chosen: choices,
      ...(list !== null
        ? {
            create: {
              title: t("issues-app-command-new"),
              kind: "add" as const,
              run: () => setFiling(true),
            },
          }
        : {}),
    },
    commands,
  };
}

/** The sidebar, which closes the column's title panel once something is chosen there. */
function IssueNavFor(props: Parameters<typeof IssueNav>[0]): ReactNode {
  const { closeNavigator } = useColumn();
  const after =
    <A extends unknown[]>(act: (...args: A) => void) =>
    (...args: A): void => {
      act(...args);
      closeNavigator();
    };
  return (
    <IssueNav
      {...props}
      onList={after(props.onList)}
      onSelect={after(props.onSelect)}
      onFile={after(props.onFile)}
      {...(props.onNewList === undefined
        ? {}
        : { onNewList: after(props.onNewList) })}
      {...(props.onEditList === undefined
        ? {}
        : { onEditList: after(props.onEditList) })}
    />
  );
}

/** Somewhere nothing is dropped on: a sheet, which is over the window. */
const NO_AREA = { current: null };

/** What adds files, in a sheet or a comment: the Open panel, a paste, or a drop on `area`, if it has one. */
function useIssueFiles(
  account: string,
  files: Attachments,
  area: { current: HTMLElement | null } | null,
  fail: (error: unknown) => void,
): IssueFiles {
  const t = useStrings();
  const dropping = useDropTarget(
    area ?? NO_AREA,
    area === null
      ? null
      : (drop) => {
          bridge.attachDropped(account, drop).then(files.add).catch(fail);
        },
  );
  return {
    attachments: files.views,
    onAttach: () => {
      bridge
        .attachChosen(account, t("issues-app-attach-title"))
        .then(files.add)
        .catch(fail);
    },
    onPasteFiles: (pasted) => {
      attachPasted(account, pasted, t("issues-app-pasted-name"))
        .then(files.add)
        .catch(fail);
    },
    onRemove: files.remove,
    dropping,
  };
}

interface OpenIssueProps {
  readonly account: string;
  readonly view: BridgeIssue;
  readonly list: Parameters<typeof IssueDetail>[0]["list"];
  readonly history: IssueHistoryState;
  readonly people: readonly { readonly id: string; readonly name: string }[];
  readonly mayEdit: boolean;
  readonly mayComment: boolean;
  readonly uploads: ReturnType<typeof useAttaching>;
  readonly mentions: (query: string) => ReturnType<typeof mentionCandidates>;
  readonly editingComment: string | null;
  readonly onEditingComment: (comment: string | null) => void;
  /** Opens an object where it is shown: a ticket's conversation in Mail. */
  readonly onLink: (object: string) => void;
  readonly fail: (error: unknown) => void;
  readonly on: Parameters<typeof IssueDetail>[0]["on"];
  readonly refusal?: Parameters<typeof IssueDetail>[0]["refusal"];
  /** Whether the page draws its actions; in iOS's stack they are the bar's. */
  readonly actions: boolean;
}

/** The issue open, with its comment box and the files it holds. */
function OpenIssue({
  account,
  view,
  list,
  history,
  people,
  mayEdit,
  mayComment,
  uploads,
  mentions,
  editingComment,
  onEditingComment,
  onLink,
  fail,
  on,
  refusal,
  actions,
}: OpenIssueProps): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  // The tickets that report it (decision 0106): each customer named as Mail names them.
  const reports: IssueReports | undefined =
    view.reports.length === 0
      ? undefined
      : {
          waiting: view.waiting,
          tickets: view.reports.map((r) => ({
            ticket: r.ticket,
            status: r.status,
            customer: r.customer === null ? null : person(r.customer).name,
            conversation: r.conversation,
          })),
          onOpen: onLink,
        };
  const area = useRef<HTMLDivElement>(null);
  const known = useMemo(
    () => [...view.attachments, ...view.comments.flatMap((c) => c.attachments)],
    [view],
  );
  const files = useAttachments(account, [], uploads, known);
  const issueFiles = useIssueFiles(account, files, area, fail);
  const comments: readonly IssueCommentShown[] = view.comments.map((c) => ({
    ...c,
    attachments: withProgress(c.attachments, uploads),
  }));
  const editing =
    editingComment === null
      ? undefined
      : comments.find((c) => c.id === editingComment);
  return (
    <div ref={area} className="cl-issues-detail-area">
      <IssueDetail
        issue={view.issue}
        description={view.description ?? null}
        attachments={withProgress(view.attachments, uploads)}
        comments={comments}
        list={list}
        history={history}
        people={people}
        mayEdit={mayEdit}
        mayComment={mayComment}
        on={on}
        actions={actions}
        {...(refusal === undefined ? {} : { refusal })}
        {...(reports === undefined ? {} : { reports })}
        composer={
          <IssueCommentBox
            files={issueFiles}
            mentions={mentions}
            onSend={(body) => {
              bridge
                .postIssueComment(account, view.issue.id, json(body), [
                  ...files.ids,
                ])
                .then(files.saved)
                .catch(fail);
              files.clear();
            }}
          />
        }
        {...(editing === undefined
          ? {}
          : {
              editing: {
                comment: editing.id,
                editor: (
                  <CommentEditor
                    key={editing.id}
                    account={account}
                    comment={editing}
                    known={known}
                    uploads={uploads}
                    mentions={mentions}
                    fail={fail}
                    onDone={() => onEditingComment(null)}
                  />
                ),
              },
            })}
      />
    </div>
  );
}

interface CommentEditorProps {
  readonly account: string;
  readonly comment: IssueCommentShown;
  readonly known: readonly AttachmentView[];
  readonly uploads: ReturnType<typeof useAttaching>;
  readonly mentions: (query: string) => ReturnType<typeof mentionCandidates>;
  readonly fail: (error: unknown) => void;
  readonly onDone: () => void;
}

/** A comment of the user's own, being changed in its place: its words and its files. */
function CommentEditor({
  account,
  comment,
  known,
  uploads,
  mentions,
  fail,
  onDone,
}: CommentEditorProps): ReactNode {
  const t = useStrings();
  const area = useRef<HTMLDivElement>(null);
  const initial = useMemo(
    () => known.filter((k) => comment.attachments.some((a) => a.id === k.id)),
    [known, comment],
  );
  const files = useAttachments(account, initial, uploads, known);
  const issueFiles = useIssueFiles(account, files, area, fail);
  const before = comment.attachments.map((a) => a.id);
  return (
    <div ref={area}>
      <IssueCommentBox
        files={issueFiles}
        mentions={mentions}
        initial={comment.body}
        editing
        onCancel={onDone}
        onSend={(body) => {
          const attachments =
            JSON.stringify(files.ids) === JSON.stringify(before)
              ? null
              : [...files.ids];
          bridge
            .editIssueComment(account, comment.id, json(body), attachments)
            .then(files.saved)
            .catch(fail);
          onDone();
        }}
      />
    </div>
  );
}

interface FileSheetProps {
  readonly account: string;
  readonly list: IssueListEntry;
  readonly component: string | null;
  readonly uploads: ReturnType<typeof useAttaching>;
  readonly mentions: (query: string) => ReturnType<typeof mentionCandidates>;
  readonly fail: (error: unknown) => void;
  readonly onClose: () => void;
  readonly onFile: (written: IssueWritten, files: readonly string[]) => void;
}

/** Filing an issue, with the files it holds; made afresh each time it opens. */
function FileSheet({
  account,
  list,
  component,
  uploads,
  mentions,
  fail,
  onClose,
  onFile,
}: FileSheetProps): ReactNode {
  const files = useAttachments(account, [], uploads);
  const issueFiles = useIssueFiles(account, files, null, fail);
  return (
    <IssueSheet
      isOpen
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose();
      }}
      list={list}
      component={component}
      files={issueFiles}
      mentions={mentions}
      onSubmit={(written) => {
        onFile(written, files.ids);
        files.saved();
      }}
    />
  );
}

interface EditSheetProps {
  readonly account: string;
  readonly view: BridgeIssue;
  readonly list: IssueListEntry;
  readonly uploads: ReturnType<typeof useAttaching>;
  readonly mentions: (query: string) => ReturnType<typeof mentionCandidates>;
  readonly fail: (error: unknown) => void;
  readonly onClose: () => void;
  readonly onSave: (written: IssueWritten, files: readonly string[]) => void;
}

/** Changing an issue's title, description and files. */
function EditSheet({
  account,
  view,
  list,
  uploads,
  mentions,
  fail,
  onClose,
  onSave,
}: EditSheetProps): ReactNode {
  const files = useAttachments(
    account,
    view.attachments,
    uploads,
    view.attachments,
  );
  const issueFiles = useIssueFiles(account, files, null, fail);
  return (
    <IssueSheet
      isOpen
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose();
      }}
      list={list}
      initial={{ title: view.issue.title, description: view.description }}
      files={issueFiles}
      mentions={mentions}
      onSubmit={(written) => {
        onSave(written, files.ids);
        files.saved();
      }}
    />
  );
}
