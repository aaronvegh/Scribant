/**
 * The previews under a message, of the links in it (spec 8.1, decision 0055): something in
 * Scribant from what the person may see, or a page outside from the server. A link with nothing
 * to show, or previews turned off for the org, shows nothing.
 */

import { useEffect, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import { previewImageUrl, type LinkPreviewView } from "@scribant/bridge";
import { LinkPreviewCard, useStrings } from "@scribant/ui";

import { objectName } from "../accounts.ts";
import { linksIn } from "./logic.ts";

/** Answers already had, so a list drawn again does not ask again; the core keeps them too. */
const answered = new Map<string, LinkPreviewView>();

function usePreview(account: string, link: string): LinkPreviewView | null {
  const key = `${account}\n${link}`;
  const [preview, setPreview] = useState<LinkPreviewView | null>(() => answered.get(key) ?? null);
  useEffect(() => {
    const known = answered.get(key);
    if (known !== undefined) {
      setPreview(known);
      return;
    }
    let live = true;
    bridge
      .linkPreview(account, link)
      .then((view) => {
        answered.set(key, view);
        if (live) setPreview(view);
      })
      .catch((error: unknown) => {
        // Offline with nothing kept, or not a link the server previews: nothing to show.
        console.debug("no preview of a link", error);
      });
    return () => {
      live = false;
    };
  }, [account, link, key]);
  return preview;
}

function Preview({ account, link }: { readonly account: string; readonly link: string }): ReactNode {
  const t = useStrings();
  const preview = usePreview(account, link);
  switch (preview?.kind) {
    case "object": {
      const name = objectName(preview.object);
      return <LinkPreviewCard kind="object" href={link} title={typeof name === "string" ? name : t(name)} place={preview.place?.name ?? null} />;
    }
    case "external":
      return (
        <LinkPreviewCard
          kind="external"
          href={link}
          siteName={preview.siteName}
          title={preview.title}
          description={preview.description}
          image={preview.image === null ? null : previewImageUrl(account, preview.image.key)}
        />
      );
    default:
      return null;
  }
}

/** The previews of the links in `body`, or nothing if it has none. */
export function Previews({ account, body }: { readonly account: string; readonly body: Record<string, unknown> | null }): ReactNode {
  const links = linksIn(body);
  if (links.length === 0) {
    return null;
  }
  return (
    <>
      {links.map((link) => (
        <Preview key={link} account={account} link={link} />
      ))}
    </>
  );
}
