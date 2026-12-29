//! Writes the seed corpus for `rpc_connection` into the directory given as the argument.
fn main() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "corpus/rpc_connection".into());
    std::fs::create_dir_all(&dir)?;
    for (i, seed) in scribant_server::fuzzing::seeds().iter().enumerate() {
        std::fs::write(format!("{dir}/seed-{i}"), seed)?;
    }
    Ok(())
}
