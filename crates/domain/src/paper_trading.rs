use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TradingProvider {
    #[serde(rename = "unspecified")]
    Unspecified,
    #[serde(rename = "ibkr", alias = "interactive_brokers", alias = "interactive_brokers_ca")]
    Ibkr,
    #[serde(rename = "topstepx", alias = "topstep_x")]
    TopstepX,
}

impl TradingProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Ibkr => "ibkr",
            Self::TopstepX => "topstepx",
        }
    }
}

impl Default for TradingProvider {
    fn default() -> Self {
        Self::Unspecified
    }
}

impl fmt::Display for TradingProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TradingProvider {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "unspecified" => Ok(Self::Unspecified),
            "ibkr" | "interactive_brokers" | "interactive_brokers_ca" => Ok(Self::Ibkr),
            "topstepx" | "topstep_x" => Ok(Self::TopstepX),
            other => Err(format!("unsupported trading provider '{other}'")),
        }
    }
}

pub type PaperTradingProvider = TradingProvider;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradingEnvironment {
    Paper,
    Live,
    Evaluation,
}

impl TradingEnvironment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Live => "live",
            Self::Evaluation => "evaluation",
        }
    }
}

impl Default for TradingEnvironment {
    fn default() -> Self {
        Self::Paper
    }
}

impl fmt::Display for TradingEnvironment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TradingEnvironment {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "paper" => Ok(Self::Paper),
            "live" => Ok(Self::Live),
            "evaluation" => Ok(Self::Evaluation),
            other => Err(format!("unsupported trading environment '{other}'")),
        }
    }
}

pub type PaperTradingEnvironment = TradingEnvironment;

#[cfg(test)]
mod tests {
    use super::{
        PaperTradingEnvironment, PaperTradingProvider, TradingEnvironment, TradingProvider,
    };
    use std::str::FromStr;

    #[test]
    fn provider_supports_ibkr_and_topstepx_aliases() {
        assert_eq!(TradingProvider::from_str("ibkr").unwrap(), TradingProvider::Ibkr);
        assert_eq!(
            TradingProvider::from_str("interactive_brokers").unwrap(),
            TradingProvider::Ibkr
        );
        assert_eq!(PaperTradingProvider::from_str("topstep_x").unwrap(), TradingProvider::TopstepX);
    }

    #[test]
    fn provider_display_defaults_to_compact_identifier() {
        assert_eq!(TradingProvider::Ibkr.to_string(), "ibkr");
        assert_eq!(PaperTradingProvider::TopstepX.to_string(), "topstepx");
        assert_eq!(PaperTradingProvider::default(), TradingProvider::Unspecified);
    }

    #[test]
    fn trading_environment_round_trips_from_strings() {
        assert_eq!(TradingEnvironment::from_str("paper").unwrap(), PaperTradingEnvironment::Paper);
        assert_eq!(TradingEnvironment::from_str("live").unwrap(), PaperTradingEnvironment::Live);
        assert_eq!(
            TradingEnvironment::from_str("evaluation").unwrap(),
            PaperTradingEnvironment::Evaluation
        );
        assert_eq!(TradingEnvironment::default(), TradingEnvironment::Paper);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperTradingSessionStatus {
    PendingConfiguration,
    Configured,
    Running,
    Stopped,
    Failed,
}

impl PaperTradingSessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PendingConfiguration => "pending_configuration",
            Self::Configured => "configured",
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

impl fmt::Display for PaperTradingSessionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PaperTradingSessionStatus {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "pending_configuration" => Ok(Self::PendingConfiguration),
            "configured" => Ok(Self::Configured),
            "running" => Ok(Self::Running),
            "stopped" => Ok(Self::Stopped),
            "failed" => Ok(Self::Failed),
            other => Err(format!("unsupported paper trading session status '{other}'")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperTradingEventLevel {
    Info,
    Warning,
    Error,
}

impl PaperTradingEventLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for PaperTradingEventLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PaperTradingEventLevel {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "info" => Ok(Self::Info),
            "warning" => Ok(Self::Warning),
            "error" => Ok(Self::Error),
            other => Err(format!("unsupported paper trading event level '{other}'")),
        }
    }
}
