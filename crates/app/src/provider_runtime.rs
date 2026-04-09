use crate::{
    config::AppConfig,
    paper_runtime::{BrokerOrderReceipt, LivePaperBroker},
};
use anyhow::{Result, bail};
use tradebot_domain::{
    Bar, ContractRoot, OrderSide, PaperTradingSessionStatus, Timeframe, TradingEnvironment,
    TradingProvider,
};
use tradebot_engine::{LiveDataRequest, LiveDataSource};
use tradebot_execution::{
    IbkrGatewayConfig, IbkrGatewayReadiness, IbkrOrderSubmission, IbkrTradingSession,
    TradingAccountSnapshot, TradingSession, trading_provider_descriptor,
};
use tradebot_storage::StoredPaperTradingSession;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProviderOrderSubmission {
    pub account_id: String,
    pub contract: tradebot_domain::ContractId,
    pub conid: i64,
    pub side: OrderSide,
    pub quantity: i32,
    pub order_id: String,
    pub order_status: Option<String>,
    pub warnings: Vec<String>,
}

impl From<IbkrOrderSubmission> for ProviderOrderSubmission {
    fn from(submission: IbkrOrderSubmission) -> Self {
        Self {
            account_id: submission.account_id,
            contract: submission.contract,
            conid: submission.conid,
            side: submission.side,
            quantity: submission.quantity,
            order_id: submission.order_id,
            order_status: submission.order_status,
            warnings: submission.warnings,
        }
    }
}

pub(crate) fn validate_provider_environment(
    provider: TradingProvider,
    environment: TradingEnvironment,
) -> Result<()> {
    if provider == TradingProvider::Unspecified {
        return Ok(());
    }

    let descriptor = trading_provider_descriptor(provider);
    if descriptor.supports_environment(environment) {
        return Ok(());
    }

    bail!(
        "{} does not support the {} environment in the current provider registry",
        descriptor.display_name,
        environment.as_str()
    )
}

pub(crate) fn load_provider_account_snapshot(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
) -> Result<Option<TradingAccountSnapshot>> {
    if !provider_supports_account_snapshot(session.provider) {
        return Ok(None);
    }

    let mut trading_session =
        connect_provider_session(config, session, ProviderOperation::AccountSnapshot)?;
    let snapshot = trading_session.sync_account()?;
    Ok(Some(snapshot))
}

pub(crate) fn load_provider_recent_bars(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
    root: ContractRoot,
    timeframe: Timeframe,
    limit: usize,
) -> Result<Vec<Bar>> {
    let request = LiveDataRequest { root, timeframe, limit };
    let trading_session = connect_provider_session(config, session, ProviderOperation::RecentBars)?;
    trading_session.latest_bars(&request)
}

pub(crate) fn connect_runtime_broker(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
) -> Result<Box<dyn LivePaperBroker>> {
    let broker = connect_provider_session(config, session, ProviderOperation::PaperRuntime)?;
    Ok(Box::new(broker))
}

pub(crate) fn submit_manual_order(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
    contract: tradebot_domain::ContractId,
    side: OrderSide,
    quantity: i32,
) -> Result<ProviderOrderSubmission> {
    let mut broker = connect_manual_order_broker(config, session)?;
    Ok(broker.submit_market_order(contract, side, quantity)?.into())
}

pub(crate) fn probe_provider_readiness(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
) -> Result<Option<IbkrGatewayReadiness>> {
    match session.provider {
        TradingProvider::Ibkr => {
            Ok(Some(connect_ibkr_session(config, session.environment)?.probe_readiness()))
        }
        TradingProvider::TopstepX | TradingProvider::Unspecified => Ok(None),
    }
}

pub(crate) fn probe_ibkr_gateway_readiness(
    config: &AppConfig,
    environment: TradingEnvironment,
) -> Result<IbkrGatewayReadiness> {
    Ok(connect_ibkr_session(config, environment)?.probe_readiness())
}

#[derive(Clone, Copy)]
enum ProviderOperation {
    AccountSnapshot,
    RecentBars,
    PaperRuntime,
    ManualOrderRouting,
}

fn provider_supports_account_snapshot(provider: TradingProvider) -> bool {
    matches!(provider, TradingProvider::Ibkr)
}

fn connect_manual_order_broker(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
) -> Result<IbkrTradingSession> {
    connect_provider_session(config, session, ProviderOperation::ManualOrderRouting)
}

fn connect_provider_session(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
    operation: ProviderOperation,
) -> Result<IbkrTradingSession> {
    match session.provider {
        TradingProvider::Ibkr => {}
        TradingProvider::TopstepX | TradingProvider::Unspecified => {
            return Err(unsupported_provider_error(session, operation));
        }
    }

    validate_operation_environment(session, operation)?;
    validate_operation_status(session, operation)?;
    connect_ibkr_session(config, session.environment)
}

fn validate_operation_environment(
    session: &StoredPaperTradingSession,
    operation: ProviderOperation,
) -> Result<()> {
    let requires_paper = matches!(
        operation,
        ProviderOperation::PaperRuntime | ProviderOperation::ManualOrderRouting
    );
    if requires_paper && session.environment != TradingEnvironment::Paper {
        match operation {
            ProviderOperation::PaperRuntime => bail!(
                "paper runtime currently supports only the ibkr paper environment, found '{}'",
                session.environment
            ),
            ProviderOperation::ManualOrderRouting => bail!(
                "paper session {} is in the '{}' environment; manual order routing is only enabled for paper IBKR sessions right now",
                session.id,
                session.environment
            ),
            _ => unreachable!("paper-only validation is only used for paper operations"),
        }
    }

    Ok(())
}

fn validate_operation_status(
    session: &StoredPaperTradingSession,
    operation: ProviderOperation,
) -> Result<()> {
    if !matches!(operation, ProviderOperation::ManualOrderRouting) {
        return Ok(());
    }

    if !matches!(
        session.status,
        PaperTradingSessionStatus::Configured | PaperTradingSessionStatus::Running
    ) {
        bail!(
            "paper session {} is '{}' and cannot route orders; start a configured session first",
            session.id,
            session.status
        );
    }

    Ok(())
}

fn unsupported_provider_error(
    session: &StoredPaperTradingSession,
    operation: ProviderOperation,
) -> anyhow::Error {
    match operation {
        ProviderOperation::RecentBars => {
            anyhow::anyhow!(
                "provider '{}' does not support broker-backed bar polling yet",
                session.provider
            )
        }
        ProviderOperation::PaperRuntime => anyhow::anyhow!(
            "paper runtime is only implemented for ibkr sessions right now, found '{}'",
            session.provider
        ),
        ProviderOperation::ManualOrderRouting => anyhow::anyhow!(
            "paper session {} uses provider '{}' but manual order routing is only implemented for ibkr",
            session.id,
            session.provider
        ),
        ProviderOperation::AccountSnapshot => anyhow::anyhow!(
            "provider '{}' does not support broker-backed account snapshots yet",
            session.provider
        ),
    }
}

fn connect_ibkr_session(
    config: &AppConfig,
    environment: TradingEnvironment,
) -> Result<IbkrTradingSession> {
    IbkrTradingSession::new(build_ibkr_gateway_config(config), environment)
}

fn build_ibkr_gateway_config(config: &AppConfig) -> IbkrGatewayConfig {
    let ibkr = config.ibkr_config();
    IbkrGatewayConfig {
        base_url: ibkr.gateway_base_url.clone(),
        account_id: ibkr.account_id.clone(),
        operator_id: ibkr.operator_id.clone(),
        roll_days_before_expiry: config.strategy.roll_days_before_expiry,
        accept_invalid_tls: ibkr.accept_invalid_tls,
        request_timeout_seconds: ibkr.request_timeout_seconds,
        compete_brokerage_session: ibkr.compete_brokerage_session,
    }
}

impl LivePaperBroker for IbkrTradingSession {
    fn sync_account_snapshot(&mut self) -> Result<TradingAccountSnapshot> {
        self.sync_account()
    }

    fn submit_market_order(
        &mut self,
        contract: tradebot_domain::ContractId,
        side: OrderSide,
        quantity: i32,
    ) -> Result<BrokerOrderReceipt> {
        let submission = self.submit_market_order(contract, side, quantity)?;
        Ok(BrokerOrderReceipt {
            contract: submission.contract,
            side: submission.side,
            quantity: submission.quantity,
            provider_order_id: Some(submission.order_id),
            status: submission.order_status,
            note: submission.warnings.join(" | "),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        connect_manual_order_broker, connect_runtime_broker, load_provider_account_snapshot,
        load_provider_recent_bars, validate_provider_environment,
    };
    use crate::config::AppConfig;
    use tradebot_domain::{
        PaperTradingSessionStatus, Timeframe, TradingEnvironment, TradingProvider,
    };
    use tradebot_storage::StoredPaperTradingSession;

    #[test]
    fn provider_runtime_validates_ibkr_paper_and_live_environments() {
        validate_provider_environment(TradingProvider::Ibkr, TradingEnvironment::Paper)
            .expect("ibkr paper should be supported");
        validate_provider_environment(TradingProvider::Ibkr, TradingEnvironment::Live)
            .expect("ibkr live should be supported");
    }

    #[test]
    fn provider_runtime_rejects_unsupported_provider_environment_pairs() {
        let error =
            validate_provider_environment(TradingProvider::TopstepX, TradingEnvironment::Live)
                .expect_err("topstep live should be rejected");
        assert!(error.to_string().contains("TopstepX / ProjectX"));
        assert!(error.to_string().contains("live"));
    }

    #[test]
    fn provider_runtime_returns_none_for_unimplemented_account_snapshot_providers() {
        let config = AppConfig::default();
        let topstep = paper_session(TradingProvider::TopstepX, TradingEnvironment::Paper);
        let unspecified = paper_session(TradingProvider::Unspecified, TradingEnvironment::Paper);

        assert_eq!(
            load_provider_account_snapshot(&config, &topstep).expect("topstep snapshot path"),
            None
        );
        assert_eq!(
            load_provider_account_snapshot(&config, &unspecified)
                .expect("unspecified snapshot path"),
            None
        );
    }

    #[test]
    fn provider_runtime_rejects_recent_bar_polling_for_unimplemented_providers() {
        let config = AppConfig::default();
        let session = paper_session(TradingProvider::TopstepX, TradingEnvironment::Paper);

        let error = load_provider_recent_bars(
            &config,
            &session,
            tradebot_domain::ContractRoot::Mes,
            Timeframe::OneMinute,
            8,
        )
        .expect_err("topstep bar polling should be rejected");
        assert!(error.to_string().contains("does not support broker-backed bar polling yet"));
    }

    #[test]
    fn provider_runtime_rejects_runtime_broker_for_non_ibkr_provider() {
        let config = AppConfig::default();
        let session = paper_session(TradingProvider::TopstepX, TradingEnvironment::Paper);

        let error = connect_runtime_broker(&config, &session)
            .err()
            .expect("non-ibkr runtime should be rejected");
        assert!(error.to_string().contains("paper runtime is only implemented for ibkr sessions"));
    }

    #[test]
    fn provider_runtime_rejects_manual_order_broker_for_non_paper_environment() {
        let config = AppConfig::default();
        let session = paper_session(TradingProvider::Ibkr, TradingEnvironment::Live);

        let error = connect_manual_order_broker(&config, &session)
            .err()
            .expect("live manual-order session should be rejected");
        assert!(
            error
                .to_string()
                .contains("manual order routing is only enabled for paper IBKR sessions")
        );
    }

    fn paper_session(
        provider: TradingProvider,
        environment: TradingEnvironment,
    ) -> StoredPaperTradingSession {
        StoredPaperTradingSession {
            id: 42,
            created_at: "2026-04-04T00:00:00Z".to_string(),
            updated_at: "2026-04-04T00:00:00Z".to_string(),
            status: PaperTradingSessionStatus::Configured,
            provider,
            environment,
            market_data_source: "demo".to_string(),
            strategy_name: "test".to_string(),
            strategy_signature: "sig".to_string(),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "mode".to_string(),
            optimization_objective: "objective".to_string(),
            root: "MES".to_string(),
            timeframe: "1m".to_string(),
            selected_recorded_at: "2026-04-04T00:00:00Z".to_string(),
            selected_test_start_at: "2026-04-04T00:00:00Z".to_string(),
            selected_test_end_at: "2026-04-04T00:00:00Z".to_string(),
            started_at: None,
            stopped_at: None,
            latest_error: None,
        }
    }
}
