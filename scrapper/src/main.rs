//! The `scrapper` command line. The macOS app (`desktop/`) has its own entry point.

use clap::Parser;

use scrapper::cli::{self, Cli};
use scrapper::logging;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    logging::init(&cli.log_level);
    let cfg = cli.load_config()?;
    cli::run(cli, cfg).await
}
