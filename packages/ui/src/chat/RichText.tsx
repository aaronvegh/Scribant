/**
 * A Scribant Rich Text document (spec 8.1, decision 0027), shown read-only as React elements:
 * never as HTML, so nothing in a message can become markup. The server has checked it against
 * the format; anything this does not know is left out rather than guessed at.
 *
 * A mention shows the person's or group's current name, and stands out when it is the user's,
 * or everyone's. A link opens through the environment, so that `coldline:` links open in the
 * app and others outside it.
 */

import type { ReactNode } from "react";

import { useChat } from "./environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";

import "./rich-text.css";

interface Node {
  readonly type?: unknown;
  readonly text?: unknown;
  readonly attrs?: Record<string, unknown>;
  readonly marks?: readonly { readonly type?: unknown; readonly attrs?: Record<string, unknown> }[];
  readonly content?: readonly Node[];
}

export interface RichTextProps {
  readonly doc: Record<string, unknown>;
  /** The names of the user's groups, so a mention of one stands out. */
  readonly myGroups?: readonly string[];
}

export function RichText({ doc, myGroups = [] }: RichTextProps): ReactNode {
  return <div className="cl-rich-text">{children(doc as Node, myGroups)}</div>;
}

function children(node: Node, groups: readonly string[]): ReactNode[] {
  return (node.content ?? []).map((child, i) => <Block key={i} node={child} groups={groups} />);
}

function str(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function Block({ node, groups }: { readonly node: Node; readonly groups: readonly string[] }): ReactNode {
  const inner = children(node, groups);
  switch (node.type) {
    case "paragraph":
      return <p>{inner}</p>;
    case "heading": {
      const level = Number(node.attrs?.["level"] ?? 1);
      return level <= 1 ? <h3>{inner}</h3> : level === 2 ? <h4>{inner}</h4> : <h5>{inner}</h5>;
    }
    case "blockquote":
      return <blockquote>{inner}</blockquote>;
    case "bulletList":
      return <ul>{inner}</ul>;
    case "orderedList": {
      const start = Number(node.attrs?.["start"] ?? 1);
      return <ol start={Number.isFinite(start) ? start : 1}>{inner}</ol>;
    }
    case "listItem":
      return <li>{inner}</li>;
    case "codeBlock":
      return (
        // A code block keeps its lines and scrolls sideways within itself, so it takes focus for
        // a keyboard to scroll it (WCAG 2.1.1).
        <pre tabIndex={0}>
          <code>{(node.content ?? []).map((t) => str(t.text)).join("")}</code>
        </pre>
      );
    case "horizontalRule":
      return <hr />;
    case "table":
      return (
        <div className="cl-rich-table">
          <table>
            <tbody>{inner}</tbody>
          </table>
        </div>
      );
    case "tableRow":
      return <tr>{inner}</tr>;
    case "tableHeader":
      return <th {...spans(node)}>{inner}</th>;
    case "tableCell":
      return <td {...spans(node)}>{inner}</td>;
    case "text":
      return <Text node={node} />;
    case "hardBreak":
      return <br />;
    case "mention":
      return <Mention attrs={node.attrs ?? {}} groups={groups} />;
    case "image":
      return <Image attrs={node.attrs ?? {}} />;
    default:
      return null;
  }
}

function spans(node: Node): { colSpan?: number; rowSpan?: number } {
  const col = Number(node.attrs?.["colspan"] ?? 1);
  const row = Number(node.attrs?.["rowspan"] ?? 1);
  return { ...(col > 1 ? { colSpan: col } : {}), ...(row > 1 ? { rowSpan: row } : {}) };
}

function Text({ node }: { readonly node: Node }): ReactNode {
  const { openLink } = useChat();
  let shown: ReactNode = str(node.text);
  for (const mark of node.marks ?? []) {
    switch (mark.type) {
      case "bold":
        shown = <strong>{shown}</strong>;
        break;
      case "italic":
        shown = <em>{shown}</em>;
        break;
      case "underline":
        shown = <u>{shown}</u>;
        break;
      case "strike":
        shown = <s>{shown}</s>;
        break;
      case "code":
        shown = <code>{shown}</code>;
        break;
      case "link": {
        const href = str(mark.attrs?.["href"]);
        shown = (
          <a
            href={href}
            onClick={(event) => {
              event.preventDefault();
              openLink(href);
            }}
          >
            {shown}
          </a>
        );
        break;
      }
      default:
        break;
    }
  }
  return shown;
}

function Mention({ attrs, groups }: { readonly attrs: Record<string, unknown>; readonly groups: readonly string[] }): ReactNode {
  const { me, person } = useChat();
  const t = useStrings();
  const kind = str(attrs["kind"]);
  const id = str(attrs["id"]);
  const label = str(attrs["label"]);
  const name =
    kind === "user" && id !== ""
      ? person(id).name
      : kind === "here"
        ? t("chat-mention-here")
        : kind === "channel"
          ? t("chat-mention-channel")
          : label;
  const mine = (kind === "user" && id === me) || (kind === "group" && groups.includes(id)) || kind === "here" || kind === "channel";
  return (
    <span className="cl-rich-mention" data-mine={mine || undefined}>
      @{name}
    </span>
  );
}

function Image({ attrs }: { readonly attrs: Record<string, unknown> }): ReactNode {
  const { imageUrl } = useChat();
  const file = str(attrs["file"]);
  if (imageUrl === undefined || file === "") {
    return null;
  }
  return <img className="cl-rich-image" src={imageUrl(file)} alt={str(attrs["alt"])} />;
}
