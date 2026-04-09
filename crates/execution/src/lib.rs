mod alert_sink;
mod ibkr;
mod ibkr_gateway;
mod paper_sink;
mod provider_catalog;
mod senders;
mod signal_card;
mod signal_message;
mod topstep;
mod topstep_provider;
mod trading_session;

pub use alert_sink::AlertExecutionSink;
pub use ibkr_gateway::{
    IbkrGatewayConfig, IbkrGatewayReadiness, IbkrOrderSubmission, IbkrTradingSession,
};
pub use paper_sink::{PaperExecutionState, SimulatedExecutionSink, SimulatedTrade};
pub use provider_catalog::{
    TradingCapability, TradingProviderDescriptor, registered_trading_providers,
    trading_provider_descriptor,
};
pub use senders::{RecordingNotificationSender, TelegramSender, TwilioSmsSender};
pub use topstep::TopstepExecutionSink;
pub use trading_session::{TradingAccountSnapshot, TradingSession};
