use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum ContractRoot {
    Mes,
    Mnq,
}

impl ContractRoot {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mes => "MES",
            Self::Mnq => "MNQ",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Mes => "Micro E-mini S&P 500",
            Self::Mnq => "Micro E-mini Nasdaq-100",
        }
    }
}

impl Display for ContractRoot {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ContractMonth {
    pub year: i32,
    pub month: u32,
}

impl ContractMonth {
    pub fn quarter_code(self) -> &'static str {
        match self.month {
            3 => "H",
            6 => "M",
            9 => "U",
            12 => "Z",
            _ => "?",
        }
    }
}

impl Display for ContractMonth {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.quarter_code(), self.year % 100)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ContractId {
    pub root: ContractRoot,
    pub month: ContractMonth,
}

impl Display for ContractId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.root, self.month)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum InstrumentId {
    Continuous(ContractRoot),
    Contract(ContractId),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContractSpec {
    pub root: ContractRoot,
    pub description: &'static str,
    pub tick_size: f64,
    pub tick_value: f64,
    pub multiplier: f64,
    pub exchange: &'static str,
    pub currency: &'static str,
}

impl ContractSpec {
    pub fn for_root(root: ContractRoot) -> Self {
        match root {
            ContractRoot::Mes => Self {
                root,
                description: root.description(),
                tick_size: 0.25,
                tick_value: 1.25,
                multiplier: 5.0,
                exchange: "CME",
                currency: "USD",
            },
            ContractRoot::Mnq => Self {
                root,
                description: root.description(),
                tick_size: 0.25,
                tick_value: 0.50,
                multiplier: 2.0,
                exchange: "CME",
                currency: "USD",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContractChain {
    pub root: ContractRoot,
    pub front_month: ContractId,
    pub next_month: ContractId,
}
