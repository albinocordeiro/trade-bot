use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PaperTradingProvider {
    #[serde(rename = "unspecified")]
    Unspecified,
    #[serde(rename = "topstepx", alias = "topstep_x")]
    TopstepX,
}

impl PaperTradingProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::TopstepX => "topstepx",
        }
    }
}

impl Default for PaperTradingProvider {
    fn default() -> Self {
        Self::Unspecified
    }
}

impl fmt::Display for PaperTradingProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PaperTradingProvider {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "unspecified" => Ok(Self::Unspecified),
            "topstepx" | "topstep_x" => Ok(Self::TopstepX),
            other => Err(format!("unsupported paper trading provider '{other}'")),
        }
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
