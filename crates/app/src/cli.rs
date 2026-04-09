use chrono::{DateTime, Utc};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use tradebot_domain::{ContractRoot, OrderSide, Timeframe, TradingEnvironment, TradingProvider};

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
    Ibkr {
        #[command(subcommand)]
        command: IbkrCommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum PaperCommand {
    Create {
        #[arg(long)]
        strategy_signature: String,
        #[arg(long, value_enum)]
        provider: Option<CliTradingProvider>,
        #[arg(long, value_enum)]
        environment: Option<CliTradingEnvironment>,
    },
    List,
    Status {
        #[arg(long)]
        session_id: Option<i64>,
    },
    Start {
        #[arg(long)]
        session_id: i64,
    },
    Order {
        #[arg(long)]
        session_id: i64,
        #[arg(long, value_enum)]
        side: CliOrderSide,
        #[arg(long)]
        quantity: Option<i32>,
    },
    Bars {
        #[arg(long)]
        session_id: i64,
        #[arg(long, value_enum, default_value_t = CliTimeframe::OneMinute)]
        timeframe: CliTimeframe,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    Run {
        #[arg(long)]
        session_id: i64,
        #[arg(long, default_value_t = 5)]
        poll_seconds: u64,
        #[arg(long, default_value_t = 200)]
        bootstrap_bars: usize,
        #[arg(long)]
        max_polls: Option<usize>,
    },
    Stop {
        #[arg(long)]
        session_id: i64,
    },
}

#[derive(Subcommand, Debug)]
pub enum IbkrCommand {
    Status {
        #[arg(long, value_enum)]
        environment: Option<CliTradingEnvironment>,
    },
    Start {
        #[arg(long, value_enum)]
        environment: Option<CliTradingEnvironment>,
        #[arg(long)]
        open: bool,
    },
    Login {
        #[arg(long)]
        open: bool,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CliTradingProvider {
    Unspecified,
    Ibkr,
    Topstepx,
}

impl From<CliPaperProvider> for TradingProvider {
    fn from(value: CliPaperProvider) -> Self {
        match value {
            CliPaperProvider::Unspecified => TradingProvider::Unspecified,
            CliPaperProvider::Topstepx => TradingProvider::TopstepX,
        }
    }
}

impl From<CliTradingProvider> for TradingProvider {
    fn from(value: CliTradingProvider) -> Self {
        match value {
            CliTradingProvider::Unspecified => TradingProvider::Unspecified,
            CliTradingProvider::Ibkr => TradingProvider::Ibkr,
            CliTradingProvider::Topstepx => TradingProvider::TopstepX,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CliTradingEnvironment {
    Paper,
    Live,
    Evaluation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CliOrderSide {
    Buy,
    Sell,
}

impl From<CliTradingEnvironment> for TradingEnvironment {
    fn from(value: CliTradingEnvironment) -> Self {
        match value {
            CliTradingEnvironment::Paper => TradingEnvironment::Paper,
            CliTradingEnvironment::Live => TradingEnvironment::Live,
            CliTradingEnvironment::Evaluation => TradingEnvironment::Evaluation,
        }
    }
}

impl From<CliOrderSide> for OrderSide {
    fn from(value: CliOrderSide) -> Self {
        match value {
            CliOrderSide::Buy => OrderSide::Buy,
            CliOrderSide::Sell => OrderSide::Sell,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CliOrderSide, CliTradingEnvironment, CliTradingProvider};
    use tradebot_domain::{OrderSide, TradingEnvironment, TradingProvider};

    #[test]
    fn cli_provider_converts_to_domain_provider() {
        assert_eq!(TradingProvider::from(CliTradingProvider::Ibkr), TradingProvider::Ibkr);
        assert_eq!(TradingProvider::from(CliTradingProvider::Topstepx), TradingProvider::TopstepX);
    }

    #[test]
    fn cli_environment_converts_to_domain_environment() {
        assert_eq!(
            TradingEnvironment::from(CliTradingEnvironment::Paper),
            TradingEnvironment::Paper
        );
        assert_eq!(
            TradingEnvironment::from(CliTradingEnvironment::Evaluation),
            TradingEnvironment::Evaluation
        );
    }

    #[test]
    fn cli_order_side_converts_to_domain_order_side() {
        assert_eq!(OrderSide::from(CliOrderSide::Buy), OrderSide::Buy);
        assert_eq!(OrderSide::from(CliOrderSide::Sell), OrderSide::Sell);
    }
}
