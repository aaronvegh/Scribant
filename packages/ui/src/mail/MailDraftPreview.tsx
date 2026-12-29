/**
 * A draft in the reading pane (spec 8.3), as Mac mail shows one chosen in Drafts: what it says,
 * to whom, and its files, with Edit to keep writing it in its compose window (decision 0075).
 * A double-click or Return on the draft in the list does the same.
 */

import { ArrowLeft, PenLine } from "lucide-react";
import { useId, type ReactNode } from "react";

import { AttachmentList } from "../attachments/Attachments.tsx";
import { Avatar } from "../avatar/Avatar.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { RichText } from "../chat/RichText.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useStacked } from "../shell/Column.tsx";
import { useMailNarrow } from "./MailLayout.tsx";
import type { MailDraft } from "./types.ts";
import { useMailWords } from "./words.ts";

import "../chat/rich-text.css";
import "./mail-reader.css";

export interface MailDraftPreviewProps {
  readonly draft: MailDraft;
  /** Opens the draft in its compose window. */
  readonly onEdit: () => void;
  /** Back to the list, in a narrow column. */
  readonly onBack?: () => void;
}

export function MailDraftPreview({ draft, onEdit, onBack }: MailDraftPreviewProps): ReactNode {
  const t = useStrings();
  const subjectId = useId();
  const { me, person, now } = useChat();
  const words = useMailWords(now());
  const narrow = useMailNarrow();
  // In iOS's stack the system's bar goes back (decision 0127).
  const stacked = useStacked();
  const mail = draft.mail;
  const subject = mail.subject === "" ? t("mail-no-subject") : mail.subject;
  const names = (ids: readonly string[]) => words.list(ids.map((id) => person(id).name));
  const addressed = [
    mail.to.length > 0 ? t("mail-to", { who: names(mail.to) }) : null,
    mail.cc.length > 0 ? t("mail-cc", { who: names(mail.cc) }) : null,
    mail.bcc.length > 0 ? t("mail-bcc", { who: names(mail.bcc) }) : null,
  ].filter((line): line is string => line !== null);
  const writer = person(me);
  return (
    <section className="cl-mail-reader-pane" aria-label={subject}>
      <div className="cl-mail-toolbar" role="toolbar" aria-label={t("mail-actions")}>
        {narrow && !stacked && onBack !== undefined && <Button variant="quiet" icon={ArrowLeft} aria-label={t("mail-back")} onPress={onBack} />}
        <Button variant="primary" icon={PenLine} onPress={onEdit}>
          {t("mail-draft-edit")}
        </Button>
      </div>
      <div className="cl-mail-reader-scroll" role="group" aria-labelledby={subjectId} tabIndex={0}>
        <div className="cl-mail-draft-note">
          <Banner tone="info" title={t(draft.sendAt === null ? "mail-draft-is" : "mail-draft-scheduled", { when: words.when(new Date(draft.sendAt ?? draft.savedAt)) })}>
            {t("mail-draft-hint")}
          </Banner>
        </div>
        <h2 id={subjectId} className="cl-mail-subject">{subject}</h2>
        <article className="cl-mail-item" data-pending={draft.pending || undefined} aria-label={t("mail-draft-label", { subject })}>
          <header className="cl-mail-item-header">
            <Avatar name={writer.name} color={writer.color} decorative />
            <div className="cl-mail-item-who">
              <span className="cl-mail-item-from">{writer.name}</span>
              <span className="cl-mail-item-to">{addressed.length === 0 ? t("mail-no-recipients") : addressed.join(", ")}</span>
            </div>
            {draft.savedAt !== "" && (
              <time className="cl-mail-item-time" dateTime={draft.savedAt}>
                {words.stamp(new Date(draft.savedAt))}
              </time>
            )}
          </header>
          <div className="cl-mail-item-body">{mail.body !== null && <RichText doc={mail.body} />}</div>
          <AttachmentList variant="message" attachments={draft.files} />
        </article>
      </div>
    </section>
  );
}
