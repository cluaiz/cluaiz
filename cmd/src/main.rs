//! The `cluaiz` program; everything is in the library (`lib.rs`).
#[tokio::main]
async fn main() -> color_eyre::Result<()> {
    cluaiz_cmd::run(|| Ok(Vec::new())).await
}
