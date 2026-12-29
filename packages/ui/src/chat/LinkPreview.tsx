/**
 * A link's preview under a message (spec 8.1, decision 0055): for something in Scribant, its
 * name and where it is, as the reader may see it; for a page outside, its site, title,
 * description and image, as the server fetched it. Pressing it opens the link.
 */

import { ExternalLink, FileText } from "lucide-react";
import type { ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import { useChat } from "./environment.tsx";

import "./link-preview.css";

export type LinkPreviewCardProps =
  | {
      readonly kind: "object";
      readonly href: string;
      readonly title: string;
      /** Where it is: "Docs · Platform". */
      readonly place: string | null;
    }
  | {
      readonly kind: "external";
      readonly href: string;
      readonly siteName: string | null;
      readonly title: string;
      readonly description: string | null;
      /** Where its image is drawn from, if it has one. */
      readonly image: string | null;
    };

export function LinkPreviewCard(props: LinkPreviewCardProps): ReactNode {
  const { openLink } = useChat();
  if (props.kind === "object") {
    return (
      <AriaButton className="cl-link-preview cl-link-preview-object" onPress={() => openLink(props.href)}>
        <FileText className="cl-link-preview-icon" aria-hidden="true" focusable="false" />
        <span className="cl-link-preview-title">{props.title}</span>
        {props.place !== null && <span className="cl-link-preview-place">{props.place}</span>}
      </AriaButton>
    );
  }
  return (
    <AriaButton className="cl-link-preview cl-link-preview-external" onPress={() => openLink(props.href)}>
      <span className="cl-link-preview-text">
        <span className="cl-link-preview-site">
          <ExternalLink className="cl-link-preview-icon" aria-hidden="true" focusable="false" />
          {props.siteName ?? new URL(props.href).hostname}
        </span>
        <span className="cl-link-preview-title">{props.title}</span>
        {props.description !== null && <span className="cl-link-preview-description">{props.description}</span>}
      </span>
      {props.image !== null && <img className="cl-link-preview-image" src={props.image} alt="" />}
    </AriaButton>
  );
}
