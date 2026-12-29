/**
 * Mail from outside in the reading pane (Phase 2 step 6, spec 6.8; decisions 0098 to 0100): the
 * gateway's banner over each item that came in, its HTML as its sender wrote it, and its remote
 * images held back until the person asks, or always for a domain they trust.
 */

import { Fragment, useCallback, useEffect, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import { GatewayBanner, MailHtml, RemoteImages, useChat, type CheckResult, type MailItem } from "@scribant/ui";

/** A check's result as the UI takes it; anything else reads as none. */
function result(value: string): CheckResult {
  return value === "pass" || value === "fail" ? value : "none";
}

/** The domain of an address, lowercased. */
export function domainOf(address: string): string {
  return (address.split("@").at(-1) ?? address).toLowerCase();
}

export interface OutsideParts {
  /** Over an item: the gateway's banner and, while they are held, its remote images. */
  readonly before: (item: MailItem) => ReactNode;
  /** In place of an item's rich text: its HTML, once read, or null for its text. */
  readonly content: (item: MailItem) => ReactNode;
}

/**
 * What the reader shows of mail from outside in a conversation. `trusted` are the domains whose
 * images load without asking (decision 0100).
 */
export function useOutside(account: string, items: readonly MailItem[], trusted: readonly string[], onLink: (href: string) => void, onFail: (error: unknown) => void): OutsideParts {
  const { person } = useChat();
  const [html, setHtml] = useState<ReadonlyMap<string, string>>(() => new Map());
  // Items whose images the person asked to load, here and now.
  const [loaded, setLoaded] = useState<ReadonlySet<string>>(() => new Set());

  const withHtml = items.filter((i) => (i.outside?.html ?? null) !== null).map((i) => i.id);
  const wanted = withHtml.filter((id) => !html.has(id)).join(",");
  useEffect(() => {
    if (wanted === "") return;
    let live = true;
    for (const id of wanted.split(",")) {
      bridge
        .mailHtml(account, id)
        .then((found) => {
          if (live && found !== null) setHtml((before) => new Map(before).set(id, found));
        })
        .catch(onFail);
    }
    return () => {
      live = false;
    };
  }, [account, wanted, onFail]);

  const address = useCallback((item: MailItem) => person(item.from).address ?? person(item.from).name, [person]);
  const showing = (item: MailItem): boolean => loaded.has(item.id) || trusted.includes(domainOf(address(item)));

  const before = (item: MailItem): ReactNode => {
    const outside = item.outside ?? null;
    if (outside === null) return null;
    // A notice Scribant made from the relay's signed report: no sender to check (decision 0102).
    if (outside.checks.relayed === true) return null;
    const images = outside.remoteImages.length;
    const domain = domainOf(address(item));
    return (
      <Fragment>
        <GatewayBanner arrival={{ address: address(item), checks: { spf: result(outside.checks.spf), dkim: result(outside.checks.dkim), dmarc: result(outside.checks.dmarc) }, images }} />
        {images > 0 && html.has(item.id) && !showing(item) && (
          <RemoteImages
            domain={domain}
            onLoad={() => setLoaded((before) => new Set(before).add(item.id))}
            onAlways={() => {
              bridge.setMailImages(account, domain, true).catch(onFail);
            }}
          />
        )}
      </Fragment>
    );
  };

  const content = (item: MailItem): ReactNode => {
    const body = html.get(item.id);
    if (body === undefined) return null;
    const images = showing(item);
    const image = (src: string): string | null => {
      if (src.startsWith("coldline-attachment:")) {
        const file = item.attachments[Number(src.slice("coldline-attachment:".length))];
        return file === undefined || file.restricted ? null : bridge.blobUrl(account, file.id);
      }
      return images ? bridge.mailImageUrl(account, item.id, src.slice("coldline-remote:".length)) : null;
    };
    return <MailHtml key={images ? "images" : "held"} html={body} image={image} onLink={onLink} />;
  };

  return { before, content };
}
