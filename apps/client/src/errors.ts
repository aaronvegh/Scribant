import type { CommandError } from "@scribant/bridge";
import { msg, type Message } from "@scribant/ui/strings";

function isCommandError(error: unknown): error is CommandError {
  return typeof error === "object" && error !== null && "kind" in error && "message" in error;
}

/** Whether the server refused the call, as it does an enrolment code it will not take. */
export function refusedCode(error: unknown): boolean {
  return isCommandError(error) && error.kind === "refused";
}

/** A failure the app words itself, in the person's language: shown as it is. */
export class Said extends Error {
  readonly said: Message;

  constructor(said: Message) {
    super(said.id);
    this.said = said;
  }
}

/**
 * What to tell the user about a failed command. The core's own message is a detail inside a
 * sentence in the person's language; the core does not yet give its errors in other languages
 * (decision 0045).
 */
export function describe(error: unknown): Message {
  if (error instanceof Said) return error.said;
  if (!isCommandError(error)) {
    return msg("error-failed", { detail: String(error) });
  }
  switch (error.kind) {
    case "unreachable":
      return msg("error-unreachable", { detail: error.message });
    case "untrusted":
      return msg("error-untrusted");
    case "orgKeyMismatch":
      return msg("error-key-mismatch");
    case "refused":
      return msg("error-refused", { detail: error.message });
    case "notAllowed":
      return msg("error-not-allowed", { detail: error.message });
    case "noAccount":
      return msg("error-no-account");
    case "failed":
      return msg("error-failed", { detail: error.message });
  }
}
