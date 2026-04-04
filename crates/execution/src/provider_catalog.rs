use tradebot_domain::{TradingEnvironment, TradingProvider};

/// Describes provider-level features that matter to orchestration and operator UX.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradingCapability {
    ExchangeTradedFutures,
    HistoricalMarketData,
    StreamingMarketData,
    BrokerPaperTrading,
    BrokerLiveTrading,
    EvaluationTrading,
    LocalGatewayRequired,
    RemoteRuntimeAllowed,
}

/// Static provider metadata keeps the CLI/app decoupled from provider-specific modules.
#[derive(Clone, Copy, Debug)]
pub struct TradingProviderDescriptor {
    pub provider: TradingProvider,
    pub display_name: &'static str,
    pub summary: &'static str,
    pub supported_environments: &'static [TradingEnvironment],
    pub capabilities: &'static [TradingCapability],
    pub operational_notes: &'static [&'static str],
}

impl TradingProviderDescriptor {
    pub fn supports_environment(&self, environment: TradingEnvironment) -> bool {
        self.supported_environments.contains(&environment)
    }

    pub fn has_capability(&self, capability: TradingCapability) -> bool {
        self.capabilities.contains(&capability)
    }
}

const UNSPECIFIED_ENVIRONMENTS: [TradingEnvironment; 0] = [];
const UNSPECIFIED_CAPABILITIES: [TradingCapability; 0] = [];
const UNSPECIFIED_NOTES: [&str; 1] =
    ["Choose a concrete provider before starting paper, evaluation, or live execution."];
const UNSPECIFIED_DESCRIPTOR: TradingProviderDescriptor = TradingProviderDescriptor {
    provider: TradingProvider::Unspecified,
    display_name: "Unspecified",
    summary: "Placeholder provider used while the operator has not chosen a concrete venue.",
    supported_environments: &UNSPECIFIED_ENVIRONMENTS,
    capabilities: &UNSPECIFIED_CAPABILITIES,
    operational_notes: &UNSPECIFIED_NOTES,
};

pub(crate) const fn unspecified_provider_descriptor() -> TradingProviderDescriptor {
    UNSPECIFIED_DESCRIPTOR
}

pub fn registered_trading_providers() -> &'static [TradingProviderDescriptor] {
    &REGISTERED_PROVIDERS
}

pub fn trading_provider_descriptor(
    provider: TradingProvider,
) -> &'static TradingProviderDescriptor {
    REGISTERED_PROVIDERS
        .iter()
        .find(|descriptor| descriptor.provider == provider)
        .unwrap_or(&REGISTERED_PROVIDERS[0])
}

use crate::{ibkr::ibkr_provider_descriptor, topstep_provider::topstepx_provider_descriptor};

static REGISTERED_PROVIDERS: [TradingProviderDescriptor; 3] =
    [unspecified_provider_descriptor(), ibkr_provider_descriptor(), topstepx_provider_descriptor()];

#[cfg(test)]
mod tests {
    use super::{TradingCapability, trading_provider_descriptor};
    use tradebot_domain::{TradingEnvironment, TradingProvider};

    #[test]
    fn ibkr_supports_paper_and_live() {
        let descriptor = trading_provider_descriptor(TradingProvider::Ibkr);

        assert!(descriptor.supports_environment(TradingEnvironment::Paper));
        assert!(descriptor.supports_environment(TradingEnvironment::Live));
        assert!(descriptor.has_capability(TradingCapability::BrokerLiveTrading));
    }

    #[test]
    fn topstepx_is_not_marked_as_broker_live() {
        let descriptor = trading_provider_descriptor(TradingProvider::TopstepX);

        assert!(descriptor.supports_environment(TradingEnvironment::Evaluation));
        assert!(!descriptor.supports_environment(TradingEnvironment::Live));
        assert!(!descriptor.has_capability(TradingCapability::BrokerLiveTrading));
    }
}
