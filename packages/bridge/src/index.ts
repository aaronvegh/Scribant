/**
 * Typed bindings to the client core's Tauri commands (decision 0017). The commands are
 * generated from the Rust command definitions in apps/client/src-tauri/src/commands.rs; run
 * scripts/gen-bridge.sh after changing them. CI fails when the generated file is out of date.
 * `blobUrl`, `previewImageUrl` and `mailImageUrl` are written by hand: they name the
 * `scribant-blob://` scheme the app serves. So are `openDocument` and `editDocument`, which
 * carry raw bytes (decision 0013).
 */
export * from "./generated.ts";
export * from "./blob.ts";
export * from "./window.ts";
export * from "./documents.ts";
