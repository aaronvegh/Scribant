# The earlier app

A React UI in a Tauri shell: the app on the Mac until the native one replaced it (decisions 0174, 0180), and on the iPhone and iPad until the native one did there (decision 0186). It is frozen: not polished, and not built on.

It stays for two reasons:

- **A document's page.** The native apps show a document in a web view, and the page in it is built from here: `src/native`, built with `pnpm --filter @scribant/client build:document` (decision 0178). That part is not frozen.
- **Other platforms.** How Windows, Linux and Android are built is decided when their phase begins, and this app is one way (decision 0187).

It builds for the Mac alone now. Its iOS project, the Swift shell round its pages and their tests were removed once the native app was on TestFlight. What the page and a system's shell say to each other is still here: the gate in `src-tauri/src/shell.rs`, with examples of every message in `src-tauri/src/shell/contract`, and the web UI's touch idiom.

- `src-tauri/`: the Rust side, thin: every command calls into `scribant-client-core`.
- `src/`: the React side, built from `@scribant/ui` and `@scribant/tokens`, reaching Rust only through `@scribant/bridge`.
