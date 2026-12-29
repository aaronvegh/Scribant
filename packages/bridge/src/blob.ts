/**
 * URLs for a file's content in the web view (decision 0031). The app serves them from the
 * encrypted cache, downloading first if the device does not hold the file, and answers ranges,
 * as media elements ask. On macOS and iOS a custom scheme is `scribant-blob://localhost`; on
 * Windows and Android it is `http://scribant-blob.localhost`.
 */

/**
 * Which content: a version, or the latest; the file itself, its thumbnail, or its preview, a
 * PDF the server made of an Office file (decision 0110).
 */
export interface BlobOptions {
  version?: number;
  thumbnail?: boolean;
  preview?: boolean;
}

const usesHttpScheme = (): boolean =>
  typeof navigator !== "undefined" && /Windows|Android/.test(navigator.userAgent);

const base = (): string => (usesHttpScheme() ? "http://scribant-blob.localhost" : "scribant-blob://localhost");

/** The URL that shows a file's content, for an `img`, `video` or `audio` element. */
export function blobUrl(account: string, file: string, options: BlobOptions = {}): string {
  const version = options.version === undefined ? "current" : String(options.version);
  const kind = options.thumbnail === true ? "thumbnail" : options.preview === true ? "preview" : "content";
  return `${base()}/${encodeURIComponent(account)}/${encodeURIComponent(file)}/${version}/${kind}`;
}

/**
 * The URL that shows a link preview's image, for an `img` element (decision 0055): the image
 * the server encoded again, kept on this device under `key`, the `key` of a `PreviewImage`.
 */
export function previewImageUrl(account: string, key: string): string {
  return `${base()}/${encodeURIComponent(account)}/link-preview/${encodeURIComponent(key)}`;
}

/**
 * The URL that shows a remote image in mail from outside, for an `img` element (decision 0100):
 * the server fetches it for the person, only if the item names it, and nothing is kept.
 */
export function mailImageUrl(account: string, item: string, url: string): string {
  const hex = Array.from(new TextEncoder().encode(url), (b) => b.toString(16).padStart(2, "0")).join("");
  return `${base()}/${encodeURIComponent(account)}/mail-image/${encodeURIComponent(item)}/${hex}`;
}
