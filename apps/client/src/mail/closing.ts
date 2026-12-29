/**
 * What closing a compose window does with its draft (decision 0075), as Mac mail does: mail
 * that was written or changed is asked about; mail left as it opened is left alone, unless the
 * draft was made for the window, when it goes with it.
 */

export interface Closing {
  /** Whether the person changed anything since the window opened. */
  readonly changed: boolean;
  /** Whether it holds anything: a recipient, a subject or words. */
  readonly hasContent: boolean;
  /** Whether the draft was made for this window, rather than opened from Drafts. */
  readonly fresh: boolean;
}

/** `ask`: Save Draft, Delete or Cancel. `keep`: close, keeping it. `drop`: close, deleting it. */
export type OnClose = "ask" | "keep" | "drop";

export function onClose({ changed, hasContent, fresh }: Closing): OnClose {
  if (changed) return hasContent ? "ask" : "drop";
  return fresh ? "drop" : "keep";
}

/** The window's address: `compose.html#account=…&draft=…`, with `&fresh` for a new draft. */
export function composeAddress(hash: string): { readonly account: string; readonly draft: string; readonly fresh: boolean } | null {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const account = params.get("account");
  const draft = params.get("draft");
  if (account === null || draft === null || account === "" || draft === "") return null;
  return { account, draft, fresh: params.has("fresh") };
}
