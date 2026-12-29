//! The Scribant app on the Mac: everything is in the library, which iOS loads too.

fn main() -> anyhow::Result<()> {
    scribant_app_lib::run()
}
