use crate::provider_catalog::{TradingCapability, TradingProviderDescriptor};
use tradebot_domain::{TradingEnvironment, TradingProvider};

const TOPSTEPX_ENVIRONMENTS: [TradingEnvironment; 2] =
    [TradingEnvironment::Paper, TradingEnvironment::Evaluation];
const TOPSTEPX_CAPABILITIES: [TradingCapability; 5] = [
    TradingCapability::ExchangeTradedFutures,
    TradingCapability::HistoricalMarketData,
    TradingCapability::StreamingMarketData,
    TradingCapability::BrokerPaperTrading,
    TradingCapability::EvaluationTrading,
];
const TOPSTEPX_NOTES: [&str; 3] = [
    "TopstepX access depends on the ProjectX API subscription rather than a traditional brokerage login.",
    "There is no sandbox environment, so paper/evaluation support must be modeled explicitly by the app.",
    "Operational rules are stricter than standard brokers, including device/runtime restrictions.",
];

pub(crate) const fn topstepx_provider_descriptor() -> TradingProviderDescriptor {
    TradingProviderDescriptor {
        provider: TradingProvider::TopstepX,
        display_name: "TopstepX / ProjectX",
        summary: "ProjectX-backed API access for Topstep-style paper/evaluation workflows.",
        supported_environments: &TOPSTEPX_ENVIRONMENTS,
        capabilities: &TOPSTEPX_CAPABILITIES,
        operational_notes: &TOPSTEPX_NOTES,
    }
}
