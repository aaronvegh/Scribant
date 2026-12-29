//! Builds the crate again when a migration is added or changed: `sqlx::migrate!` reads the
//! migrations when it compiles, and Cargo does not otherwise look at them.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
