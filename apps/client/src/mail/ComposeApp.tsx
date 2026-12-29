/**
 * A compose window (spec 8.3, decision 0075): one draft, written in a window of its own as in
 * Mac mail. Mail keeps the draft before opening the window, which loads it, keeps it as the
 * person writes, and sends it. Closing the window, by its button or ⌘W, asks Save Draft, Delete
 * or Cancel if anything was written or changed.
 *
 * Files are attached from the toolbar's paperclip or ⇧⌘A, a paste, or a drop anywhere on the
 * window (decision 0076).
 */

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { DirectoryView, MailDraftView } from "@scribant/bridge";
import { Banner, ChatEnvironmentProvider, MailCompose, MailPlaceholder, useStrings, type Attached, type Composed, type MailComposeHandle, type Message } from "@scribant/ui";

import { attachedFrom, attachPasted, useAttaching, useFiles } from "../attachments.ts";
import { useDropTarget } from "../drops.ts";
import { describe } from "../errors.ts";
import { useAppearance } from "../useAppearance.ts";
import { titleWindow } from "../sheet.ts";
import { useContextMenu } from "../useContextMenu.ts";
import { useFullScreen } from "../useFullScreen.ts";
import { usePlatform } from "../system/useIosShell.ts";
import { useLive } from "../useLive.ts";
import { composeAddress, onClose } from "./closing.ts";
import { composed, useCandidates, useDraftSteps, useMailEnvironment } from "./environment.ts";

export function ComposeApp(): ReactNode {
  const t = useStrings();
  // Applied to this window; the choice is made in the Settings window.
  useAppearance();
  // A native edit menu on a right-click, never the web view's (decision 0073).
  useContextMenu();
  const [address] = useState(() => composeAddress(window.location.hash));
  if (address === null) return <MailPlaceholder>{t("compose-gone")}</MailPlaceholder>;
  return <Compose account={address.account} draft={address.draft} fresh={address.fresh} />;
}

interface ComposeProps {
  readonly account: string;
  readonly draft: string;
  readonly fresh: boolean;
}

function Compose({ account, draft, fresh }: ComposeProps): ReactNode {
  const t = useStrings();
  const [notice, setNotice] = useState<Message | null>(null);
  const fail = useCallback((error: unknown) => setNotice(describe(error)), []);
  const fullScreen = useFullScreen();
  // On iOS a sheet of the system's, whose bar holds the title and has no window's controls
  // (decision 0129).
  const sheet = usePlatform() === "ios";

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
  const settingsLive = useLive(account, { kind: "mailSettings" });
  const draftsLive = useLive(account, { kind: "mailDrafts" });

  // The draft as the window opened on it; what is written after is the window's own.
  const [opened, setOpened] = useState<MailDraftView | null | undefined>(undefined);
  useEffect(() => {
    if (opened !== undefined || draftsLive.state !== "ready") return;
    setOpened(draftsLive.value.find((d) => d.id === draft) ?? null);
  }, [opened, draftsLive, draft]);

  // A link in words being written is not followed on a press (the composer's links do not
  // open), so a compose window has nowhere to send one.
  const ignoreLink = useCallback(() => undefined, []);
  const environment = useMailEnvironment({ account, me: me ?? "", directory, onLink: ignoreLink, fail });
  const candidates = useCandidates(directory, me ?? "");

  // A save, send or delete that fails keeps the window open, showing why, with the mail in it.
  const stepFailed = useRef(false);
  const stepFail = useCallback(
    (error: unknown) => {
      stepFailed.current = true;
      fail(error);
    },
    [fail],
  );
  const steps = useDraftSteps(stepFail);
  const started = useRef(false);
  if (!started.current) {
    started.current = true;
    steps.reset(draft);
  }
  const handle = useRef<MailComposeHandle | null>(null);

  // Files attached: shown from the draft's views of them, or their uploads, with progress.
  const uploads = useAttaching(account);
  const files = useFiles(uploads, opened?.files ?? []);
  const attached = useCallback(
    (done: readonly bridge.UploadView[]): readonly Attached[] => {
      files.remember(done);
      return done.flatMap((u) => {
        const file = attachedFrom(u);
        return file === null ? [] : [file];
      });
    },
    [files],
  );
  const failedToAttach = useCallback(
    (error: unknown): readonly Attached[] => {
      fail(error);
      return [];
    },
    [fail],
  );
  const windowRef = useRef<HTMLElement>(null);
  const dropping = useDropTarget(windowRef, (drop) => {
    bridge
      .attachDropped(account, drop)
      .then((done) => handle.current?.add(attached(done)))
      .catch(fail);
  });

  /** Closes the window once what was asked of the draft is done, if it all was. */
  const finish = useCallback(() => {
    steps.then(async (id) => {
      if (!stepFailed.current) await bridge.finishCompose();
      return id;
    });
  }, [steps]);
  // Once the window is closing, nothing more is kept. A save that was waiting when the person
  // chose Delete would otherwise come after the draft was dropped, and keep the mail again as a
  // new draft.
  const closing = useRef(false);
  const drop = useCallback(() => {
    stepFailed.current = false;
    closing.current = true;
    handle.current?.stop();
    steps.then(async (id) => {
      if (id !== null) await bridge.clearMailDraft(account, id);
      return null;
    });
    finish();
  }, [steps, account, finish]);

  // Asked to close, by the window's button or ⌘W: the window stays until this decides.
  const asking = useRef(false);
  useEffect(() => {
    const stop = bridge.onComposeClose(() => {
      const mail = handle.current;
      if (mail === null) {
        finish();
        return;
      }
      const what = onClose({ changed: mail.changed(), hasContent: mail.hasContent(), fresh });
      if (what === "keep") {
        stepFailed.current = false;
        mail.keepNow();
        mail.stop();
        finish();
      } else if (what === "drop") {
        drop();
      } else if (!asking.current) {
        asking.current = true;
        bridge
          .askToKeepDraft({
            title: t("compose-keep-title"),
            message: t("compose-keep-message"),
            save: t("compose-keep-save"),
            delete: t("compose-keep-delete"),
            cancel: t("compose-keep-cancel"),
          })
          .then((choice) => {
            if (choice === "save") {
              stepFailed.current = false;
              mail.keepNow();
              mail.stop();
              finish();
            } else if (choice === "delete") {
              drop();
            }
          })
          .catch(fail)
          .finally(() => {
            asking.current = false;
          });
      }
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [fresh, t, finish, drop, fail]);

  const senders = navLive.state === "ready" ? navLive.value.mailboxes : null;
  const settings = settingsLive.state === "ready" ? settingsLive.value : null;
  const setTitle = useCallback((title: string) => titleWindow(title), []);

  const failed = [directoryLive, navLive, settingsLive, draftsLive].find((l) => l.state === "failed");
  const banner = notice !== null && <Banner tone="info" title={t(notice)} onDismiss={() => setNotice(null)} />;

  if (failed !== undefined && failed.state === "failed") {
    return <MailPlaceholder>{t("compose-failed", { detail: t(describe(failed.error)) })}</MailPlaceholder>;
  }
  if (opened === null) return <MailPlaceholder>{t("compose-gone")}</MailPlaceholder>;
  if (opened === undefined || senders === null || me === null || directory === null) {
    return <main className="app-loading" aria-busy="true" />;
  }

  return (
    <ChatEnvironmentProvider value={environment}>
      <main className="compose-window" ref={windowRef}>
        {banner}
        <MailCompose
          ref={handle}
          title={t(opened.mail.replyTo !== null ? "mail-app-reply" : opened.mail.forwarded !== null ? "mail-app-forward" : "mail-app-new")}
          onTitle={setTitle}
          initial={opened.mail as Composed}
          sendAt={opened.sendAt}
          mailboxes={senders}
          candidates={candidates}
          templates={settings?.templates ?? []}
          windowControls={!fullScreen && !sheet}
          titled={!sheet}
          files={files.resolve}
          dropping={dropping}
          onAttach={() => bridge.attachChosen(account, t("mail-app-attach-title")).then(attached, failedToAttach)}
          onPasteFiles={(pasted) => attachPasted(account, pasted, t("mail-app-pasted-name")).then(attached, failedToAttach)}
          onRemoved={(file) =>
            steps.then(async (id) => {
              await bridge.cancelAttachment(account, file).catch((error: unknown) => console.debug("letting go of an attachment", error));
              return id;
            })
          }
          onDraft={(mail, sendAt) => {
            if (closing.current) return;
            steps.then((id) => bridge.saveMailDraft(account, id, composed(mail), sendAt === null ? null : sendAt.toISOString()));
          }}
          onSend={(mail) => {
            stepFailed.current = false;
            steps.then(async (id) => {
              await bridge.sendMail(account, id, composed(mail));
              return null;
            });
            finish();
          }}
          onScheduled={() => {
            stepFailed.current = false;
            finish();
          }}
        />
      </main>
    </ChatEnvironmentProvider>
  );
}
