use chrono::{DateTime, Utc};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use tradebot_domain::{ContractRoot, Timeframe};

#[derive(Parser, Debug)]
#[command(author, version, about = "Futures signals-first trade bot")]
pub struct Cli {
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub database: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    Demo,
    ImportDatabento {
        #[arg(long, value_enum, default_value_t = CliRoot::Mnq)]
        root: CliRoot,
        #[arg(long, value_enum, default_value_t = CliTimeframe::OneMinute)]
        timeframe: CliTimeframe,
        #[arg(long)]
        start: DateTime<Utc>,
        #[arg(long)]
        end: DateTime<Utc>,
    },
    Backtest {
        #[arg(long, value_enum, default_value_t = CliRoot::Mnq)]
        root: CliRoot,
        #[arg(long, value_enum, default_value_t = CliTimeframe::OneMinute)]
        timeframe: CliTimeframe,
        #[arg(long)]
        start: Option<DateTime<Utc>>,
        #[arg(long)]
        end: Option<DateTime<Utc>>,
    },
    Signals {
        #[arg(long, value_enum, default_value_t = CliRoot::Mnq)]
        root: CliRoot,
        #[arg(long, value_enum, default_value_t = CliTimeframe::OneMinute)]
        timeframe: CliTimeframe,
        #[arg(long)]
        start: Option<DateTime<Utc>>,
        #[arg(long)]
        end: Option<DateTime<Utc>>,
    },
    Tui {
        #[arg(long, value_enum, default_value_t = CliRoot::Mnq)]
        root: CliRoot,
        #[arg(long, value_enum, default_value_t = CliTimeframe::OneMinute)]
        timeframe: CliTimeframe,
        #[arg(long)]
        start: Option<DateTime<Utc>>,
        #[arg(long)]
        end: Option<DateTime<Utc>>,
        #[arg(long, default_value_t = 1000)]
        playback_ms: u64,
    },
    Paper {
        #[command(subcommand)]
        command: PaperCommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum PaperCommand {
    Create {
        #[arg(long)]
        strategy_signature: String,
        #[arg(long, value_enum)]
        provider: Option<CliPaperProvider>,
    },
    List,
    Status {
        #[arg(long)]
        session_id: Option<i64>,
    },
    Stop {
        #[arg(long)]
        session_id: i64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CliRoot {
    Mes,
    Mnq,
}

impl From<CliRoot> for ContractRoot {
    fn from(value: CliRoot) -> Self {
        match value {
            CliRoot::Mes => ContractRoot::Mes,
            CliRoot::Mnq => ContractRoot::Mnq,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CliTimeframe {
    OneMinute,
    FiveMinutes,
}

impl From<CliTimeframe> for Timeframe {
    fn from(value: CliTimeframe) -> Self {
        match value {
            CliTimeframe::OneMinute => Timeframe::OneMinute,
            CliTimeframe::FiveMinutes => Timeframe::FiveMinutes,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CliPaperProvider {
    Unspecified,
    Topstepx,
}
