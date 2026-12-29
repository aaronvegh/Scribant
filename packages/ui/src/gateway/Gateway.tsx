/**
 * Mail from outside in Mail (Phase 2 step 6, spec 6.8 and 8.3; decisions 0098 to 0100): the
 * gateway's banner over mail that came in, its sanitised HTML with remote images held back, the
 * warning when mail goes both inside and outside, what became of mail sent outside, and mail
 * held in quarantine.
 */

import { Clock, FileX, Inbox, ShieldAlert, Trash2 } from "lucide-react";
import { useEffect, useId, useRef, type ReactNode } from "react";

import { Avatar } from "../avatar/Avatar.tsx";
import { Badge } from "../badge/Badge.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { personColor, useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import type { MailDelivery } from "../mail/types.ts";
import type { Arrival, CheckResult, Quarantined, QuarantineReason, SenderChecks } from "./types.ts";

import "./gateway.css";

type Strings = ReturnType<typeof useStrings>;

/** The checks a sender passed, by name: "SPF, DKIM". */
function passed(checks: SenderChecks): string[] {
  return (
    [
      ["SPF", checks.spf],
      ["DKIM", checks.dkim],
      ["DMARC", checks.dmarc],
    ] as const
  )
    .filter(([, result]) => result === "pass")
    .map(([name]) => name);
}

/** Over mail that came in through the gateway: who it is from, and whether they checked out. */
export function GatewayBanner({ arrival }: { readonly arrival: Arrival }): ReactNode {
  const t = useStrings();
  const ok = passed(arrival.checks);
  return (
    <div className="cl-gateway-banner">
      <Banner tone="outside" title={t("gateway-from-outside")}>
        {ok.length > 0 ? t("gateway-verified", { address: arrival.address, checks: ok.join(", ") }) : t("gateway-unverified", { address: arrival.address })}
      </Banner>
    </div>
  );
}

export interface RemoteImagesProps {
  /** The sender's domain, for loading its images always. */
  readonly domain: string;
  readonly onLoad: () => void;
  readonly onAlways: () => void;
}

/** Remote images held back until the person asks; then fetched through the server (spec 6.8). */
export function RemoteImages({ domain, onLoad, onAlways }: RemoteImagesProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-gateway-banner">
      <Banner
        tone="info"
        title={t("gateway-images-held")}
        actions={
          <>
            <Button variant="quiet" onPress={onAlways}>
              {t("gateway-images-always", { domain })}
            </Button>
            <Button variant="secondary" onPress={onLoad}>
              {t("gateway-images-load")}
            </Button>
          </>
        }
      >
        {t("gateway-images-why")}
      </Banner>
    </div>
  );
}

/** In the compose window, when mail goes to people inside the team and outside it (spec 8.3). */
export function MixedRecipients({ outside }: { readonly outside: readonly string[] }): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  return (
    <div className="cl-gateway-mixed">
      <Banner tone="outside" title={t("gateway-mixed")} live>
        {t("gateway-mixed-who", { who: words.list(outside) })}
      </Banner>
    </div>
  );
}

function reasonWords(t: Strings, reason: QuarantineReason): string {
  switch (reason.kind) {
    case "forged":
      return t("gateway-reason-dmarc", { domain: reason.domain });
    case "spam":
      return t("gateway-reason-spam");
    case "failed":
      return t("gateway-reason-failed");
  }
}

/** A quarantined row's mark: why it was held. */
export function QuarantineMark({ reason }: { readonly reason: QuarantineReason }): ReactNode {
  const t = useStrings();
  switch (reason.kind) {
    case "forged":
      return <Badge tone="danger">{t("gateway-mark-dmarc")}</Badge>;
    case "spam":
      return <Badge tone="neutral">{t("gateway-mark-spam")}</Badge>;
    case "failed":
      return <Badge tone="neutral">{t("gateway-mark-failed")}</Badge>;
  }
}

/** Why held mail was held, from the gateway's word for it and the sender's address. */
export function quarantineReason(held: string, address: string): QuarantineReason {
  if (held === "forged") return { kind: "forged", domain: address.split("@").at(-1) ?? address };
  return held === "spam" ? { kind: "spam" } : { kind: "failed" };
}

export interface DeliveryNotesProps {
  /** What happened to each outside recipient. */
  readonly delivery: readonly MailDelivery[];
  /** A recipient's address, by contact. */
  readonly address: (contact: string) => string;
}

/**
 * What became of mail sent outside, shown only when it is wrong, as Mac mail does (decision
 * 0100): a banner for each address it could not reach, with what that server said, and a quiet
 * line for each it is still trying.
 */
export function DeliveryNotes({ delivery, address }: DeliveryNotesProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  const failed = delivery.filter((d) => d.status === "failed");
  const waiting = delivery.filter((d) => d.status === "waiting");
  if (failed.length === 0 && waiting.length === 0) return null;
  return (
    <div className="cl-gateway-delivery">
      {failed.map((d) => (
        <Banner key={d.contact} tone="danger" title={t("gateway-undelivered", { address: address(d.contact) })}>
          {d.reply === null ? t("gateway-undelivered-stopped") : t("gateway-undelivered-reply", { reply: d.reply })}
        </Banner>
      ))}
      {waiting.length > 0 && (
        <ul className="cl-gateway-waiting">
          {waiting.map((d) => (
            <li key={d.contact}>
              <Clock className="cl-gateway-waiting-icon" aria-hidden="true" focusable="false" />
              {d.next === null
                ? t("gateway-sending", { address: address(d.contact) })
                : t("gateway-sending-until", { address: address(d.contact), time: words.time(new Date(d.next)) })}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** The schemes the gateway leaves in an image's `src` (decision 0098). */
const REMOTE = "coldline-remote:";
const ATTACHED = "coldline-attachment:";

/** Attributes copied only as `MailHtml` decides, or never: styles, and what loads or goes. */
const LOADS = new Set(["style", "src", "srcset", "href", "background", "action", "formaction", "poster", "xlink:href", "ping"]);

/** Elements never shown, whatever the server sent: what runs, loads or submits. */
const NEVER = new Set(["script", "style", "link", "meta", "base", "iframe", "frame", "frameset", "object", "embed", "form", "input", "button", "select", "textarea", "svg", "math", "template", "audio", "video", "source", "track", "picture"]);

export interface MailHtmlProps {
  /** The sanitised HTML (decision 0098). */
  readonly html: string;
  /**
   * Where an image in it shows from: its `src` as the gateway left it, `coldline-remote:` and
   * its address, or `coldline-attachment:` and its place among the item's attachments. Null
   * keeps it from loading.
   */
  readonly image: (src: string) => string | null;
  /** Opens a link the person clicks, outside the app. */
  readonly onLink: (href: string) => void;
}

/**
 * Mail from outside as its sender wrote it: the HTML the server sanitised, shown in a shadow
 * root of its own, so that its styles and the app's keep apart (decision 0100). It is parsed
 * where nothing in it runs, and again cleared of anything that could run or load; its inline
 * styles are applied one property at a time, since the app's content policy refuses style
 * attributes; images load only from where `image` says; links open outside the app.
 */
export function MailHtml({ html, image, onLink }: MailHtmlProps): ReactNode {
  const t = useStrings();
  const host = useRef<HTMLDivElement>(null);
  const latest = useRef({ image, onLink });
  latest.current = { image, onLink };
  useEffect(() => {
    const element = host.current;
    if (element === null) return;
    const root = element.shadowRoot ?? element.attachShadow({ mode: "open" });
    root.replaceChildren(shown(html, (src) => latest.current.image(src)));
    const click = (event: Event): void => {
      const target = event.target instanceof Element ? event.target.closest("a") : null;
      if (target === null) return;
      event.preventDefault();
      const href = target.getAttribute("href");
      if (href !== null && /^(https?|mailto):/iu.test(href)) latest.current.onLink(href);
    };
    root.addEventListener("click", click);
    return () => root.removeEventListener("click", click);
  }, [html]);
  return <div ref={host} className="cl-gateway-html" role="document" aria-label={t("gateway-html-label")} />;
}

/** `html` as nodes to show: parsed inert, cleared again, its styles and images applied. */
function shown(html: string, image: (src: string) => string | null): DocumentFragment {
  const parsed = new DOMParser().parseFromString(html, "text/html");
  const out = document.createDocumentFragment();
  const copy = (from: Node, to: Node): void => {
    for (const child of Array.from(from.childNodes)) {
      if (child.nodeType === Node.TEXT_NODE) {
        to.appendChild(document.createTextNode(child.textContent ?? ""));
        continue;
      }
      if (child.nodeType !== Node.ELEMENT_NODE) continue;
      const source = child as Element;
      const tag = source.localName;
      if (NEVER.has(tag)) continue;
      const made = document.createElement(tag);
      for (const attribute of Array.from(source.attributes)) {
        if (!LOADS.has(attribute.name.toLowerCase()) && !attribute.name.toLowerCase().startsWith("on")) made.setAttribute(attribute.name, attribute.value);
      }
      const style = source.getAttribute("style");
      if (style !== null) made.style.cssText = style;
      if (tag === "a") {
        const href = source.getAttribute("href");
        if (href !== null && /^(https?|mailto):/iu.test(href)) {
          made.setAttribute("href", href);
          made.setAttribute("rel", "noopener noreferrer");
        }
        // A link the sender did not colour reads as the app's links do, in every theme.
        if (made.style.color === "") made.style.color = "var(--cl-accent)";
      }
      if (tag === "img") {
        const src = source.getAttribute("src") ?? "";
        const from = src.startsWith(REMOTE) || src.startsWith(ATTACHED) ? image(src) : null;
        if (from !== null) made.setAttribute("src", from);
        made.style.maxInlineSize = "100%";
        made.style.blockSize = "auto";
      }
      copy(source, made);
      to.appendChild(made);
    }
  };
  copy(parsed.body, out);
  return out;
}

function checkWords(t: Strings, check: string, result: CheckResult): string {
  switch (result) {
    case "pass":
      return t("gateway-check-pass", { check });
    case "fail":
      return t("gateway-check-fail", { check });
    case "none":
      return t("gateway-check-none", { check });
  }
}

export interface QuarantineReaderProps {
  readonly mail: Quarantined;
  readonly onRelease: () => void;
  readonly onDelete: () => void;
}

/**
 * Mail held in quarantine, for the mailbox's people: why it was held, what the checks found,
 * and its words as plain text, with its links and files held back until it is released.
 */
export function QuarantineReader({ mail, onRelease, onDelete }: QuarantineReaderProps): ReactNode {
  const t = useStrings();
  const subjectId = useId();
  const { now } = useChat();
  const words = useMailWords(now());
  const at = new Date(mail.at);
  const checks: readonly [string, CheckResult][] = [
    ["SPF", mail.checks.spf],
    ["DKIM", mail.checks.dkim],
    ["DMARC", mail.checks.dmarc],
  ];
  return (
    <section className="cl-mail-reader-pane" aria-label={mail.subject}>
      <div className="cl-mail-toolbar" role="toolbar" aria-label={t("mail-actions")}>
        <Button variant="secondary" icon={Inbox} onPress={onRelease}>
          {t("gateway-release")}
        </Button>
        <Button variant="secondary" icon={Trash2} onPress={onDelete}>
          {t("gateway-delete")}
        </Button>
      </div>
      <div className="cl-mail-reader-scroll" role="group" aria-labelledby={subjectId} tabIndex={0}>
        <h2 id={subjectId} className="cl-mail-subject">{mail.subject}</h2>
        <div className="cl-gateway-banner">
          <Banner tone="danger" icon={ShieldAlert} title={t("gateway-quarantined")}>
            {t("gateway-quarantine-why", { reason: reasonWords(t, mail.reason) })}
          </Banner>
        </div>
        <ul className="cl-gateway-checks" aria-label={t("gateway-checks")}>
          {checks.map(([name, result]) => (
            <li key={name}>
              <Badge tone={result === "pass" ? "success" : result === "fail" ? "danger" : "neutral"}>{checkWords(t, name, result)}</Badge>
            </li>
          ))}
          {mail.score !== null && (
            <li>
              <Badge tone={mail.score >= 5 ? "danger" : "neutral"}>{t("gateway-spam-score", { score: mail.score, most: 10 })}</Badge>
            </li>
          )}
        </ul>
        <article className="cl-mail-item" aria-label={mail.name}>
          <header className="cl-mail-item-header">
            <Avatar name={mail.name} color={personColor(mail.address)} decorative />
            <div className="cl-mail-item-who">
              <span className="cl-mail-item-from">
                {mail.name}
                <Badge tone="outside">{t("mail-outside")}</Badge>
              </span>
              <span className="cl-mail-item-to">{mail.address}</span>
            </div>
            <time className="cl-mail-item-time" dateTime={mail.at}>
              {words.stamp(at)}
            </time>
          </header>
          <p className="cl-gateway-text">{mail.text}</p>
          {mail.attachments.length > 0 && (
            <ul className="cl-gateway-files">
              {mail.attachments.map((file) => (
                <li key={file} className="cl-gateway-file">
                  <FileX className="cl-gateway-file-icon" aria-hidden="true" focusable="false" />
                  {t("gateway-attachment-blocked", { file })}
                </li>
              ))}
            </ul>
          )}
        </article>
      </div>
    </section>
  );
}
