mod auth;
mod bundle;
mod cli;
mod commands;
mod config;
mod diff;
mod eval;
mod sheets;
mod snapshot;
mod tsv;

use anyhow::Result;
use clap::Parser;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = cli::Cli::parse();
    cli::dispatch(cli).await
}
