/**
 * A message window (spec 8.3): one conversation in a window of its own, as a double-click opens
 * one in Mac mail. It reads, replies, forwards, files and stars as Mail's reading pane does, and
 * its toolbar is the window's title bar.
 *
 * The main window keeps the menu bar (decision 0047). While this window is in front, Mail's
 * commands there act on its conversation: it tells the main window what the menu shows of it,
 * and acts on the commands chosen while it is in front. Discuss in Chat and links are the main
 * window's to show, so they are handed to it, and it comes forward.
 */

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { DirectoryView } from "@scribant/bridge";
import { Banner, ChatEnvironmentProvider, MailPlaceholder, useStrings, type MailNavigationData, type Message } from "@scribant/ui";

import { describe } from "../errors.ts";
import { menuAction } from "../menu.ts";
import { useAppearance } from "../useAppearance.ts";
import { useContextMenu } from "../useContextMenu.ts";
import { useFullScreen } from "../useFullScreen.ts";
import { useLive } from "../useLive.ts";
import { Conversation, type ConversationActions, type ReadingState } from "./Conversation.tsx";
import { useMailEnvironment } from "./environment.ts";
import { messageAddress, messageWindow, runCommand } from "./message.ts";
import { discussWith, linkTo, useWriting } from "./writing.ts";

export function MessageApp(): ReactNode {
  const t = useStrings();
  // Applied to this window; the choice is made in the Settings window.
  useAppearance();
  // A native edit menu on a right-click, never the web view's (decision 0073).
  useContextMenu();
  const [address] = useState(() => messageAddress(window.location.hash));
  if (address === null) return <MailPlaceholder>{t("message-gone")}</MailPlaceholder>;
  return <MessageWindow account={address.account} conversation={address.conversation} mailboxId={address.mailbox} />;
}

interface MessageWindowProps {
  readonly account: string;
  readonly conversation: string;
  readonly mailboxId: string | null;
}

function MessageWindow({ account, conversation, mailboxId }: MessageWindowProps): ReactNode {
  const t = useStrings();
  const [notice, setNotice] = useState<Message | null>(null);
  const fail = useCallback((error: unknown) => setNotice(describe(error)), []);
  const fullScreen = useFullScreen();

  const [me, setMe] = useState<string | null>(null);
  useEffect(() => {
    bridge
      .accounts()
      .then((all) => setMe(all.find((a) => a.id === account)?.user ?? null))
      .catch(fail);
  }, [account, fail]);
  const directoryLive = useLive(account, { kind: "directory" });
  const directory: DirectoryView | null = directoryLive.state === "ready" ? directoryLive.value : null;
  const navLive = useLive(account, { kind: "mailNavigation" });
  const navigation: MailNavigationData | null = navLive.state === "ready" ? navLive.value : null;
  const settingsLive = useLive(account, { kind: "mailSettings" });
  const settings = settingsLive.state === "ready" ? settingsLive.value : null;
  const own = navigation?.mailboxes.find((m) => m.own) ?? null;
  const mailbox = mailboxId === null ? null : (navigation?.mailboxes.find((m) => m.id === mailboxId) ?? null);

  // A link opens in the main window, in the app that shows what it names.
  const onLink = useCallback(
    (object: string) => {
      bridge.tellMainWindow({ kind: "open", account, object }).catch(fail);
    },
    [account, fail],
  );
  const environment = useMailEnvironment({ account, me: me ?? "", directory, onLink, fail });
  const { mine, begin, write, subjectWith, replyTo } = useWriting({ account, me: me ?? "", navigation, settings, mailbox, fail });

  // The menu bar's Mail commands, chosen while this window is in front.
  const actions = useRef<ConversationActions | null>(null);
  const latest = useRef(write);
  latest.current = write;
  useEffect(() => {
    const label = messageWindow(conversation);
    const stop = bridge.onMenu(({ id, window: front }) => {
      if (front !== label) return;
      const action = menuAction(id);
      if (action?.kind !== "command" || actions.current === null) return;
      runCommand(action.id, actions.current, latest.current);
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [conversation]);
  const onReading = useCallback(
    (state: ReadingState | null) => {
      // The menu bar shows whether it is starred and can be filed; the rest is iOS's bar's.
      const view = state === null ? null : { starred: state.starred, archivable: state.archivable };
      bridge.tellMainWindow({ kind: "reading", state: view }).catch(fail);
    },
    [fail],
  );

  const close = useCallback(() => {
    bridge.closeWindow().catch(fail);
  }, [fail]);

  if (me === null || navigation === null) return <main className="app-loading" aria-busy="true" />;
  return (
    <ChatEnvironmentProvider value={environment}>
      <main className="message-window">
        {notice !== null && <Banner tone="info" title={t(notice)} onDismiss={() => setNotice(null)} />}
        <Conversation
          account={account}
          conversation={conversation}
          mailbox={mailbox}
          own={own}
          navigation={navigation}
          trusted={settings?.images ?? []}
          mine={mine}
          onReplyTo={replyTo}
          onWrite={begin}
          subjectWith={subjectWith}
          // Archived, deleted or marked unread: done with, as the reading pane is.
          onClose={close}
          onDiscuss={(item) => {
            const body = linkTo(item, item.subject === "" ? t("mail-app-no-subject") : item.subject);
            bridge.tellMainWindow({ kind: "discuss", account, people: discussWith(item, directory, me), body }).catch(fail);
          }}
          onFail={fail}
          actions={actions}
          onReading={onReading}
          titleBar={fullScreen ? "plain" : "controls"}
        />
      </main>
    </ChatEnvironmentProvider>
  );
}
