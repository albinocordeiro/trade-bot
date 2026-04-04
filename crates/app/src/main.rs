mod cli;
mod commands;
mod config;
mod env_runtime;
mod optimizer_strategy;
mod paper_runtime;
mod provider_runtime;

use anyhow::Result;
use clap::Parser;
use cli::{Cli, Command};
use config::AppConfig;
use tracing_subscriber::EnvFilter;
use tradebot_storage::SqliteRepository;

fn main() -> Result<()> {
    env_runtime::load_dotenv()?;

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let cli = Cli::parse();
    let config = AppConfig::load(cli.config.as_deref(), cli.database.clone())?;
    let repository = SqliteRepository::new(&config.storage.database_path)?;

    commands::run(cli.command.unwrap_or(Command::Demo), &config, &repository)
}
