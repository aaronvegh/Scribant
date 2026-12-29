//! Tauri's build step: the app's context, capabilities and permissions.

use anyhow::Context as _;

include!("src/shell_commands.rs");

fn main() -> anyhow::Result<()> {
    // The shell's commands are a plugin's, so that Tauri passes them to the system's side of a
    // shell (decision 0126). Each gets a permission, which `capabilities/ios-shell.json` gives
    // the main window.
    tauri_build::try_build(tauri_build::Attributes::new().plugin(
        "scribant-shell",
        tauri_build::InlinedPlugin::new().commands(&COMMANDS),
    ))
    .context("Tauri's build step")?;
    Ok(())
}
