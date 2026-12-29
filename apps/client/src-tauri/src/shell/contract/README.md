# The shell's contract, by example

Every message between the page and a system's shell (decision 0126), as JSON. The Rust gate's
tests read these files (`apps/client/src-tauri/src/shell/tests.rs`): the gate lets through every
command in `accepted.json` and refuses every one in `refused.json`; every event in `events.json`
is a `ShellEvent`.

The shell these were written with was iOS's, in Swift, whose tests read the same files. It went
when the native app took the Tauri app's place on the iPhone and iPad (decisions 0186, 0187). A
shell for another platform is written against these.

Add an example here when the contract gains a message or a rule.
