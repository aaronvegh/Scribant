/**
 * An open document's editor and the client core (decision 0013): the core owns the document,
 * and the editor's Yjs mirror exchanges Yjs v1 updates with it as raw bytes.
 *
 * - `openDocument` subscribes on a channel, whose first message is the whole document, as an
 *   update to apply; each update made elsewhere follows, and JSON says what the user may do
 *   with it and when they can no longer see it.
 * - `editDocument` sends one of the editor's own updates.
 *
 * Written by hand because they carry raw bytes, which the generated commands do not; their
 * types are generated (`DocumentMessage`, `OpenedView`).
 */

import { Channel, invoke } from "@tauri-apps/api/core";

import type { DocumentMessage, OpenedView } from "./generated.ts";

export interface DocumentListener {
  /** A Yjs v1 update to apply to the mirror: the whole document first, then each made elsewhere. */
  update(update: Uint8Array): void;
  /** What the user may do with it, or that they can no longer see it. */
  message(message: DocumentMessage): void;
}

/** Opens `document` for an editor whose events go to `listener`. */
export function openDocument(account: string, document: string, listener: DocumentListener): Promise<OpenedView> {
  const channel = new Channel<ArrayBuffer | DocumentMessage>();
  channel.onmessage = (message) => {
    if (message instanceof ArrayBuffer) listener.update(new Uint8Array(message));
    else listener.message(message);
  };
  return invoke<OpenedView>("open_document", { account, document, channel });
}

/** Sends an update the editor made to `document`, open in editor `viewer`. */
export function editDocument(account: string, document: string, viewer: number, update: Uint8Array): Promise<null> {
  return invoke<null>("edit_document", update, { headers: { account, document, viewer: String(viewer) } });
}
