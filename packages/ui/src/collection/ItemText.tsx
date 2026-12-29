/**
 * An item's name and, below it, an optional second line: a person's role, a severity's meaning, a
 * message's preview. Used by options, menu items, list rows and tree items.
 *
 * The second line is part of the item's name, after a comma that only assistive technology hears.
 * That keeps all of the item's visible text in its name (WCAG 2.5.3, label in name), and reads
 * as "High, A feature is broken". Typing to jump matches the item's `textValue`, its name alone.
 */

import type { ReactNode } from "react";
import { VisuallyHidden } from "react-aria";
import { Text } from "react-aria-components";

import "./item.css";

export interface ItemTextProps {
  readonly label: string;
  readonly description?: string | undefined;
  /** Bold, for an item that needs attention: an unread message, say. */
  readonly emphasized?: boolean | undefined;
  /**
   * `"label"` inside an item that names itself from its label slot (an option or a menu item).
   * Elsewhere the text is plain.
   */
  readonly slot?: "label" | undefined;
}

export function ItemText({ label, description, emphasized = false, slot }: ItemTextProps): ReactNode {
  const content = (
    <>
      <span className="cl-item-label" data-emphasized={emphasized || undefined}>
        {label}
      </span>
      {description !== undefined && (
        <>
          <VisuallyHidden>,</VisuallyHidden>{" "}
          <span className="cl-item-description">{description}</span>
        </>
      )}
    </>
  );
  return slot === undefined ? (
    <span className="cl-item-text">{content}</span>
  ) : (
    <Text slot={slot} className="cl-item-text">
      {content}
    </Text>
  );
}
