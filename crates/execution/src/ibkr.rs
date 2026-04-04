use crate::provider_catalog::{TradingCapability, TradingProviderDescriptor};
use tradebot_domain::{TradingEnvironment, TradingProvider};

const IBKR_ENVIRONMENTS: [TradingEnvironment; 2] =
    [TradingEnvironment::Paper, TradingEnvironment::Live];
const IBKR_CAPABILITIES: [TradingCapability; 6] = [
    TradingCapability::ExchangeTradedFutures,
    TradingCapability::HistoricalMarketData,
    TradingCapability::StreamingMarketData,
    TradingCapability::BrokerPaperTrading,
    TradingCapability::BrokerLiveTrading,
    TradingCapability::LocalGatewayRequired,
];
const IBKR_NOTES: [&str; 2] = [
    "IBKR is the default broker-backed path for Canada, paper trading, live trading, and futures.",
    "Paper and live sessions typically require TWS or IB Gateway lifecycle management.",
];

pub(crate) const fn ibkr_provider_descriptor() -> TradingProviderDescriptor {
    TradingProviderDescriptor {
        provider: TradingProvider::Ibkr,
        display_name: "Interactive Brokers",
        summary: "Broker-backed paper/live trading with futures support and mature API surfaces.",
        supported_environments: &IBKR_ENVIRONMENTS,
        capabilities: &IBKR_CAPABILITIES,
        operational_notes: &IBKR_NOTES,
    }
}
