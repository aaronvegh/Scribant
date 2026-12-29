/**
 * Attachments as the components take them (decision 0076): the shape of `@scribant/bridge`'s
 * `AttachmentView`, which the app passes straight through, written here so that the component
 * library does not depend on the bridge.
 */

/** A file being uploaded from this device: how far along, or why it stopped. */
export interface AttachmentUpload {
  /** The upload's id, to try it again. */
  readonly id: string;
  readonly sent: number;
  readonly size: number;
  /** `waiting` for the network, `sending`, or `failed`. */
  readonly status: string;
  readonly error: string | null;
}

/** One file a message or mail attaches. */
export interface Attachment {
  readonly id: string;
  /** None when it is restricted. */
  readonly name: string | null;
  readonly mediaType: string | null;
  readonly size: number | null;
  /** Whether the server made a thumbnail of it. */
  readonly thumbnail: boolean;
  readonly width: number | null;
  readonly height: number | null;
  /** The reader cannot see it, or it has not arrived (spec 4.5). */
  readonly restricted: boolean;
  readonly upload: AttachmentUpload | null;
}

/** A file just attached: enough to place it before its view comes back. */
export interface Attached {
  readonly id: string;
  readonly name: string;
  readonly mediaType: string;
}

/** What can be done with an attachment's file, which the app gives through the environment. */
export interface AttachmentActions {
  /** Where its content, or its thumbnail, is drawn from. */
  readonly url: (file: string, thumbnail: boolean) => string;
  /** Opens it in its default app. */
  readonly open: (file: string) => void;
  /** Asks where to save a copy, and saves it there. */
  readonly save: (file: string) => void;
  /** Tries a stopped upload again. */
  readonly retry: (upload: string) => void;
}

/** Whether a file is an image the web view can draw. */
export function isImage(mediaType: string | null): boolean {
  return mediaType !== null && /^image\/(png|jpeg|gif|webp|heic|heif|avif|bmp|svg\+xml)$/u.test(mediaType);
}
