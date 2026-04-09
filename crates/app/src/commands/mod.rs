use crate::{cli::Command, config::AppConfig};
use anyhow::Result;
use tradebot_storage::SqliteRepository;

mod ibkr;
mod imports;
mod optimization;
mod paper;
mod research;
mod shared;

pub fn run(command: Command, config: &AppConfig, repository: &SqliteRepository) -> Result<()> {
    match command {
        Command::Demo => research::run_demo(config, repository),
        Command::ImportDatabento { root, timeframe, start, end } => {
            let imported = imports::import_databento(
                root.into(),
                timeframe.into(),
                start,
                end,
                config,
                repository,
            )?;
            println!(
                "imported {imported} bars from Databento into {}",
                config.storage.database_path.display()
            );
            Ok(())
        }
        Command::Backtest { root, timeframe, start, end } => {
            let report = research::run_backtest(
                root.into(),
                timeframe.into(),
                start,
                end,
                &config.market_data.preferred_source,
                config,
                repository,
            )?;
            println!(
                "backtest stored: bars={}, signals={}, realized_pnl={:.2}",
                report.metrics.processed_bars,
                report.metrics.generated_signals,
                report.metrics.realized_pnl,
            );
            Ok(())
        }
        Command::Signals { root, timeframe, start, end } => {
            let sent = research::run_signal_replay(
                root.into(),
                timeframe.into(),
                start,
                end,
                &config.market_data.preferred_source,
                config,
                repository,
            )?;
            println!("signal replay stored {sent} notifications");
            Ok(())
        }
        Command::Tui { root, timeframe, start, end, playback_ms } => research::run_tui_replay(
            root.into(),
            timeframe.into(),
            start,
            end,
            playback_ms,
            &config.market_data.preferred_source,
            config,
            repository,
        ),
        Command::Paper { command } => paper::run_paper_command(command, config, repository),
        Command::Ibkr { command } => ibkr::run_ibkr_command(command, config),
    }
}
