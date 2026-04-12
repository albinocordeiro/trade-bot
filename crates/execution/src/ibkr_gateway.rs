use anyhow::{Context, Result, anyhow, bail};
use chrono::{TimeZone, Utc};
use reqwest::StatusCode;
use reqwest::blocking::Client;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};
use tradebot_domain::{
    Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, OrderSide, PaperPosition,
    PositionSide, Timeframe, TradeRecommendation, TradingEnvironment, TradingProvider,
};
use tradebot_engine::{
    ExecutionContext, ExecutionReport, ExecutionSink, LiveDataRequest, LiveDataSource,
    QuarterlyRollPolicy,
};

use crate::TradingAccountSnapshot;

#[derive(Clone, Debug, PartialEq)]
pub struct IbkrGatewayConfig {
    pub base_url: String,
    pub account_id: Option<String>,
    pub operator_id: String,
    pub roll_days_before_expiry: u64,
    pub accept_invalid_tls: bool,
    pub request_timeout_seconds: u64,
    pub compete_brokerage_session: bool,
}

impl Default for IbkrGatewayConfig {
    fn default() -> Self {
        Self {
            base_url: "https://localhost:5152/v1/api".to_string(),
            account_id: None,
            operator_id: "tradebot".to_string(),
            roll_days_before_expiry: 8,
            accept_invalid_tls: true,
            request_timeout_seconds: 10,
            compete_brokerage_session: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IbkrGatewayReadiness {
    Unreachable { details: String },
    LoginRequired { authenticated: bool, connected: bool, message: Option<String> },
    BrokerageSessionInitRequired { details: String },
    AuthenticatedUnknownContext { details: String },
    WrongEnvironment { expected: TradingEnvironment, actual: TradingEnvironment },
    AccountMismatch { configured_account: String, observed_accounts: Vec<String> },
    Ready { account_id: String },
}

impl IbkrGatewayReadiness {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unreachable { .. } => "unreachable",
            Self::LoginRequired { .. } => "login_required",
            Self::BrokerageSessionInitRequired { .. } => "brokerage_session_init_required",
            Self::AuthenticatedUnknownContext { .. } => "authenticated_unknown_context",
            Self::WrongEnvironment { .. } => "wrong_environment",
            Self::AccountMismatch { .. } => "account_mismatch",
            Self::Ready { .. } => "ready",
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
}

pub struct IbkrTradingSession {
    config: IbkrGatewayConfig,
    environment: TradingEnvironment,
    client: Client,
}

impl IbkrTradingSession {
    pub fn new(config: IbkrGatewayConfig, environment: TradingEnvironment) -> Result<Self> {
        let client = Client::builder()
            .danger_accept_invalid_certs(config.accept_invalid_tls)
            .http1_only()
            .timeout(Duration::from_secs(config.request_timeout_seconds.max(1)))
            .build()
            .context("could not build IBKR gateway HTTP client")?;

        Ok(Self { config, environment, client })
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}/{}", self.config.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        self.client
            .get(self.endpoint(path))
            .send()
            .with_context(|| format!("GET {path} failed"))?
            .error_for_status()
            .with_context(|| format!("GET {path} returned an error status"))?
            .json::<T>()
            .with_context(|| format!("GET {path} returned an unexpected response body"))
    }

    fn post_json<T: for<'de> Deserialize<'de>, B: serde::Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        self.client
            .post(self.endpoint(path))
            .json(body)
            .send()
            .with_context(|| format!("POST {path} failed"))?
            .error_for_status()
            .with_context(|| format!("POST {path} returned an error status"))?
            .json::<T>()
            .with_context(|| format!("POST {path} returned an unexpected response body"))
    }

    fn post_empty<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        self.client
            .post(self.endpoint(path))
            .body(String::new())
            .send()
            .with_context(|| format!("POST {path} failed"))?
            .error_for_status()
            .with_context(|| format!("POST {path} returned an error status"))?
            .json::<T>()
            .with_context(|| format!("POST {path} returned an unexpected response body"))
    }

    fn post_value<B: serde::Serialize>(&self, path: &str, body: &B) -> Result<Value> {
        self.client
            .post(self.endpoint(path))
            .json(body)
            .send()
            .with_context(|| format!("POST {path} failed"))?
            .error_for_status()
            .with_context(|| format!("POST {path} returned an error status"))?
            .json::<Value>()
            .with_context(|| format!("POST {path} returned an unexpected response body"))
    }

    fn post_empty_value(&self, path: &str) -> Result<Value> {
        self.client
            .post(self.endpoint(path))
            .body(String::new())
            .send()
            .with_context(|| format!("POST {path} failed"))?
            .error_for_status()
            .with_context(|| format!("POST {path} returned an error status"))?
            .json::<Value>()
            .with_context(|| format!("POST {path} returned an unexpected response body"))
    }

    fn auth_status(&self) -> Result<IbkrAuthStatus> {
        self.get_json("/iserver/auth/status").or_else(|_| self.post_empty("/iserver/auth/status"))
    }

    fn sso_validate_has_valid_login(&self) -> bool {
        self.get_json::<Value>("/sso/validate").ok().is_some_and(|value| {
            value.get("RESULT").and_then(Value::as_bool).unwrap_or(false)
                || value.get("EXPIRES").and_then(Value::as_u64).is_some_and(|expiry| expiry > 0)
        })
    }

    fn tickle_has_gateway_session(&self) -> bool {
        self.post_empty_value("/tickle").ok().is_some_and(|value| {
            value
                .get("session")
                .and_then(Value::as_str)
                .is_some_and(|session| !session.trim().is_empty())
                || value.get("ssoExpires").and_then(Value::as_u64).is_some_and(|expiry| expiry > 0)
        })
    }

    fn has_valid_gateway_login(&self) -> bool {
        self.sso_validate_has_valid_login() || self.tickle_has_gateway_session()
    }

    fn initialize_brokerage_session(&self) -> Result<IbkrAuthStatus> {
        self.post_json(
            "/iserver/auth/ssodh/init",
            &serde_json::json!({
                "publish": true,
                "compete": self.config.compete_brokerage_session,
            }),
        )
    }

    fn brokerage_accounts(&self) -> Result<IbkrBrokerageAccountsResponse> {
        self.get_json("/iserver/accounts")
    }

    fn portfolio_accounts(&self) -> Result<Vec<IbkrPortfolioAccount>> {
        self.get_json("/portfolio/accounts")
    }

    fn ledger(&self, account_id: &str) -> Result<HashMap<String, IbkrLedgerEntry>> {
        self.get_json(&format!("/portfolio/{account_id}/ledger"))
    }

    fn positions_page(&self, account_id: &str, page_id: usize) -> Result<Vec<IbkrPositionRecord>> {
        self.get_json(&format!("/portfolio/{account_id}/positions/{page_id}"))
    }

    fn futures_contracts(
        &self,
        root: ContractRoot,
    ) -> Result<HashMap<String, Vec<IbkrFutureContract>>> {
        self.get_json(&format!("/trsrv/futures?symbols={}", root.as_str()))
    }

    fn market_data_history(
        &self,
        conid: i64,
        request: &LiveDataRequest,
    ) -> Result<IbkrHistoricalDataResponse> {
        let period = ibkr_history_period(request);
        let bar = ibkr_history_bar(request.timeframe);
        self.client
            .get(self.endpoint("/iserver/marketdata/history"))
            .query(&[
                ("conid", conid.to_string()),
                ("exchange", contract_exchange(request.root).to_string()),
                ("period", period),
                ("bar", bar.to_string()),
                ("outsideRth", "true".to_string()),
                ("barType", "last".to_string()),
            ])
            .send()
            .context("GET /iserver/marketdata/history failed")?
            .error_for_status()
            .context("GET /iserver/marketdata/history returned an error status")?
            .json::<IbkrHistoricalDataResponse>()
            .context("GET /iserver/marketdata/history returned an unexpected response body")
    }

    pub fn probe_readiness(&self) -> IbkrGatewayReadiness {
        let auth_status = match self.auth_status() {
            Ok(status) => status,
            Err(error) => {
                if let Some(status) = auth_status_http_status(&error) {
                    if self.has_valid_gateway_login() {
                        return IbkrGatewayReadiness::BrokerageSessionInitRequired {
                            details: format!(
                                "gateway login is valid, but the IBKR brokerage session still needs initialization (auth status {})",
                                status.as_u16()
                            ),
                        };
                    }
                }
                if let Some(readiness) = readiness_from_auth_status_error(&error) {
                    return readiness;
                }
                return IbkrGatewayReadiness::Unreachable { details: format!("{error:#}") };
            }
        };

        if !auth_status.authenticated || !auth_status.connected {
            return if self.has_valid_gateway_login() {
                IbkrGatewayReadiness::BrokerageSessionInitRequired {
                    details:
                        "gateway login is valid, but the IBKR brokerage session still needs initialization"
                            .to_string(),
                }
            } else {
                IbkrGatewayReadiness::LoginRequired {
                    authenticated: auth_status.authenticated,
                    connected: auth_status.connected,
                    message: normalize_optional_text(auth_status.message),
                }
            };
        }

        let brokerage_accounts = match self.brokerage_accounts() {
            Ok(accounts) => accounts,
            Err(error) => {
                return IbkrGatewayReadiness::AuthenticatedUnknownContext {
                    details: format!(
                        "IBKR authenticated, but account visibility could not be loaded from /iserver/accounts: {error:#}"
                    ),
                };
            }
        };

        let portfolio_accounts = match self.portfolio_accounts() {
            Ok(accounts) => accounts,
            Err(error) => {
                return IbkrGatewayReadiness::AuthenticatedUnknownContext {
                    details: format!(
                        "IBKR authenticated, but account visibility could not be loaded from /portfolio/accounts: {error:#}"
                    ),
                };
            }
        };

        if brokerage_accounts.is_paper.is_none() {
            return IbkrGatewayReadiness::AuthenticatedUnknownContext {
                details: "IBKR authenticated, but the gateway did not report whether the active session is paper or live.".to_string(),
            };
        }

        if let Some(readiness) = self.probe_environment_mismatch(&brokerage_accounts) {
            return readiness;
        }

        match self.probe_account_context(&brokerage_accounts, &portfolio_accounts) {
            Ok(account_id) => IbkrGatewayReadiness::Ready { account_id },
            Err(readiness) => readiness,
        }
    }

    fn probe_environment_mismatch(
        &self,
        brokerage_accounts: &IbkrBrokerageAccountsResponse,
    ) -> Option<IbkrGatewayReadiness> {
        let actual = match brokerage_accounts.is_paper {
            Some(true) => TradingEnvironment::Paper,
            Some(false) => TradingEnvironment::Live,
            None => return Some(IbkrGatewayReadiness::AuthenticatedUnknownContext {
                details: "IBKR authenticated, but the gateway did not report whether the active session is paper or live.".to_string(),
            }),
        };

        match self.environment {
            TradingEnvironment::Paper if actual != TradingEnvironment::Paper => {
                Some(IbkrGatewayReadiness::WrongEnvironment { expected: self.environment, actual })
            }
            TradingEnvironment::Live if actual != TradingEnvironment::Live => {
                Some(IbkrGatewayReadiness::WrongEnvironment { expected: self.environment, actual })
            }
            TradingEnvironment::Evaluation => None,
            _ => None,
        }
    }

    fn probe_account_context(
        &self,
        brokerage_accounts: &IbkrBrokerageAccountsResponse,
        portfolio_accounts: &[IbkrPortfolioAccount],
    ) -> std::result::Result<String, IbkrGatewayReadiness> {
        let configured_account = normalize_optional_text(self.config.account_id.clone());
        let selected_account = normalize_optional_text(brokerage_accounts.selected_account.clone());
        let accessible_accounts = sanitized_accounts(&brokerage_accounts.accounts);
        let visible_accounts =
            portfolio_accounts.iter().map(|account| account.account_id.clone()).collect::<Vec<_>>();
        let visible_accounts = sanitized_accounts(&visible_accounts);
        let observed_accounts = merge_observed_accounts(
            &accessible_accounts,
            &visible_accounts,
            selected_account.as_deref(),
        );

        if let Some(configured_account) = configured_account.as_deref() {
            if !accessible_accounts.is_empty()
                && !accessible_accounts.iter().any(|account| account == configured_account)
            {
                return Err(IbkrGatewayReadiness::AccountMismatch {
                    configured_account: configured_account.to_string(),
                    observed_accounts,
                });
            }

            if !visible_accounts.is_empty()
                && !visible_accounts.iter().any(|account| account == configured_account)
            {
                return Err(IbkrGatewayReadiness::AccountMismatch {
                    configured_account: configured_account.to_string(),
                    observed_accounts,
                });
            }

            if accessible_accounts.is_empty()
                && visible_accounts.is_empty()
                && selected_account
                    .as_deref()
                    .is_some_and(|selected_account| selected_account != configured_account)
            {
                return Err(IbkrGatewayReadiness::AccountMismatch {
                    configured_account: configured_account.to_string(),
                    observed_accounts,
                });
            }
        }

        let has_account_evidence = selected_account.is_some()
            || !accessible_accounts.is_empty()
            || !visible_accounts.is_empty();
        if !has_account_evidence {
            return Err(IbkrGatewayReadiness::AuthenticatedUnknownContext {
                details: "IBKR authenticated, but the gateway did not return any account visibility or selection data.".to_string(),
            });
        }

        configured_account
            .or(selected_account)
            .or_else(|| accessible_accounts.first().cloned())
            .or_else(|| visible_accounts.first().cloned())
            .ok_or_else(|| IbkrGatewayReadiness::AuthenticatedUnknownContext {
                details:
                    "IBKR authenticated, but trade-bot could not resolve an account from the returned context."
                        .to_string(),
            })
    }

    fn ensure_authenticated(&self) -> Result<IbkrAuthStatus> {
        let initial_status = match self.auth_status() {
            Ok(status) => status,
            Err(error) => {
                if auth_status_http_status(&error).is_some_and(|status| {
                    status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN
                }) {
                    let refreshed_status = self.initialize_brokerage_session()?;
                    if refreshed_status.authenticated && refreshed_status.connected {
                        return Ok(refreshed_status);
                    }

                    bail!(
                        "IBKR brokerage session is not authenticated: {}",
                        refreshed_status
                            .message
                            .as_deref()
                            .filter(|message| !message.is_empty())
                            .unwrap_or(
                                "open the local Client Portal Gateway, finish login, then retry so the brokerage session can initialize"
                            )
                    );
                }

                return Err(error);
            }
        };
        if initial_status.authenticated && initial_status.connected {
            return Ok(initial_status);
        }

        if !initial_status.connected && !self.has_valid_gateway_login() {
            bail!(
                "IBKR Client Portal Gateway is not connected. Launch the gateway, open localhost:5152, and sign in first."
            );
        }

        let refreshed_status = self.initialize_brokerage_session()?;
        if refreshed_status.authenticated && refreshed_status.connected {
            return Ok(refreshed_status);
        }

        bail!(
            "IBKR brokerage session is not authenticated: {}",
            refreshed_status
                .message
                .as_deref()
                .filter(|message| !message.is_empty())
                .unwrap_or("sign in through the local Client Portal Gateway and retry")
        )
    }

    fn resolve_account(
        &self,
        brokerage_accounts: &IbkrBrokerageAccountsResponse,
        portfolio_accounts: &[IbkrPortfolioAccount],
    ) -> Result<String> {
        let configured_account = self
            .config
            .account_id
            .as_deref()
            .filter(|account_id| !account_id.trim().is_empty())
            .map(str::to_string);

        let accessible_accounts = brokerage_accounts.accounts.to_vec();
        let visible_portfolio_accounts =
            portfolio_accounts.iter().map(|account| account.account_id.clone()).collect::<Vec<_>>();

        let selected = configured_account
            .or_else(|| brokerage_accounts.selected_account.clone())
            .or_else(|| accessible_accounts.first().cloned())
            .or_else(|| visible_portfolio_accounts.first().cloned())
            .ok_or_else(|| anyhow!("IBKR did not return any accessible accounts"))?;

        if !accessible_accounts.is_empty() && !accessible_accounts.contains(&selected) {
            bail!(
                "configured IBKR account '{}' is not present in /iserver/accounts: {:?}",
                selected,
                accessible_accounts
            );
        }
        if !visible_portfolio_accounts.is_empty() && !visible_portfolio_accounts.contains(&selected)
        {
            bail!(
                "configured IBKR account '{}' is not present in /portfolio/accounts: {:?}",
                selected,
                visible_portfolio_accounts
            );
        }

        Ok(selected)
    }

    fn ensure_environment_matches(
        &self,
        brokerage_accounts: &IbkrBrokerageAccountsResponse,
    ) -> Result<()> {
        match (self.environment, brokerage_accounts.is_paper) {
            (TradingEnvironment::Paper, Some(true))
            | (TradingEnvironment::Live, Some(false))
            | (TradingEnvironment::Evaluation, _) => Ok(()),
            (TradingEnvironment::Paper, Some(false)) => bail!(
                "IBKR gateway is authenticated to a live account. Sign in with the dedicated paper-trading username before starting a paper session."
            ),
            (TradingEnvironment::Live, Some(true)) => bail!(
                "IBKR gateway is authenticated to a paper account. Sign in with the live username before starting a live session."
            ),
            (_, None) => Ok(()),
        }
    }

    fn snapshot_positions(&self, account_id: &str) -> Result<Vec<PaperPosition>> {
        let mut page_id = 0;
        let mut positions = Vec::new();

        loop {
            let page = self.positions_page(account_id, page_id)?;
            let page_len = page.len();
            positions.extend(page.into_iter().filter_map(parse_supported_paper_position));
            if page_len == 0 || page_len < 30 || page_id >= 20 {
                break;
            }
            page_id += 1;
        }

        Ok(positions)
    }

    fn resolve_future_conid(&self, contract: ContractId) -> Result<i64> {
        let contracts = self.futures_contracts(contract.root)?;
        let symbol_contracts = contracts.get(contract.root.as_str()).ok_or_else(|| {
            anyhow!(
                "IBKR did not return any futures contracts for {} via /trsrv/futures",
                contract.root
            )
        })?;

        symbol_contracts
            .iter()
            .find(|candidate| candidate.contract_month() == Some(contract.month))
            .map(|candidate| candidate.conid)
            .ok_or_else(|| {
                anyhow!(
                    "IBKR did not return a contract id for {} in the current futures chain",
                    contract
                )
            })
    }

    fn live_contract_for_request(&self, request: &LiveDataRequest) -> ContractId {
        QuarterlyRollPolicy::new(self.config.roll_days_before_expiry)
            .front_month_for(request.root, Utc::now())
    }

    fn place_order(
        &self,
        account_id: &str,
        contract: ContractId,
        conid: i64,
        side: OrderSide,
        quantity: i32,
    ) -> Result<Value> {
        if quantity <= 0 {
            bail!("order quantity must be at least 1 contract");
        }
        if self.config.operator_id.trim().is_empty() {
            bail!("IBKR operator_id must be configured before routing futures orders");
        }

        let client_order_id = format!(
            "tradebot-{}-{}-{}-{}",
            account_id,
            contract,
            match side {
                OrderSide::Buy => "buy",
                OrderSide::Sell => "sell",
            },
            Utc::now().timestamp()
        );
        let request = IbkrPlaceOrdersRequest {
            orders: vec![IbkrOrderRequest {
                acct_id: account_id.to_string(),
                conid,
                manual_indicator: true,
                ext_operator: self.config.operator_id.clone(),
                sec_type: format!("{conid}:FUT"),
                client_order_id,
                order_type: "MKT".to_string(),
                side: ibkr_order_side_value(side).to_string(),
                tif: "DAY".to_string(),
                ticker: contract.root.as_str().to_string(),
                quantity,
                referrer: "tradebot".to_string(),
            }],
        };

        self.post_value(&format!("/iserver/account/{account_id}/orders"), &request)
    }

    fn confirm_reply(&self, reply_id: &str) -> Result<Value> {
        self.post_value(&format!("/iserver/reply/{reply_id}"), &json!({ "confirmed": true }))
    }

    fn finalize_order_submission(
        &self,
        mut response: Value,
        contract: ContractId,
        side: OrderSide,
        quantity: i32,
        account_id: &str,
        conid: i64,
    ) -> Result<IbkrOrderSubmission> {
        let mut warnings = Vec::new();

        for _ in 0..8 {
            let parsed = parse_order_response(response)?;
            warnings.extend(parsed.messages);

            if let Some(reply_id) = parsed.reply_id {
                response = self.confirm_reply(&reply_id)?;
                continue;
            }

            let order_id = parsed.order_id.ok_or_else(|| {
                anyhow!("IBKR did not return an order id after acknowledging order warnings")
            })?;

            return Ok(IbkrOrderSubmission {
                account_id: account_id.to_string(),
                contract,
                conid,
                side,
                quantity,
                order_id,
                order_status: parsed.order_status,
                warnings,
            });
        }

        bail!("IBKR order confirmation required too many reply acknowledgements")
    }

    pub fn submit_market_order(
        &mut self,
        contract: ContractId,
        side: OrderSide,
        quantity: i32,
    ) -> Result<IbkrOrderSubmission> {
        let _auth_status = self.ensure_authenticated()?;
        let brokerage_accounts = self.brokerage_accounts()?;
        self.ensure_environment_matches(&brokerage_accounts)?;
        let portfolio_accounts = self.portfolio_accounts()?;
        let account_id = self.resolve_account(&brokerage_accounts, &portfolio_accounts)?;
        let conid = self.resolve_future_conid(contract)?;
        let response = self.place_order(&account_id, contract, conid, side, quantity)?;
        self.finalize_order_submission(response, contract, side, quantity, &account_id, conid)
    }

    pub fn connect_and_snapshot(&mut self) -> Result<TradingAccountSnapshot> {
        crate::TradingSession::sync_account(self)
    }
}

impl LiveDataSource for IbkrTradingSession {
    fn latest_bars(&self, request: &LiveDataRequest) -> Result<Vec<Bar>> {
        if request.limit == 0 {
            return Ok(Vec::new());
        }

        // Validate the gateway session first so bar requests fail with the same actionable
        // authentication/environment messages as account sync and order routing.
        let _auth_status = self.ensure_authenticated()?;
        let brokerage_accounts = self.brokerage_accounts()?;
        self.ensure_environment_matches(&brokerage_accounts)?;

        // Resolve the active contract through the same roll policy the rest of the app uses so
        // recent bars line up with routed orders and strategy decisions.
        let contract = self.live_contract_for_request(request);
        let conid = self.resolve_future_conid(contract)?;
        let response = self.market_data_history(conid, request)?;
        if let Some(message) = response.message.as_deref().filter(|message| !message.is_empty()) {
            bail!("IBKR market-data request failed: {message}");
        }

        // Translate the transport payload close to the HTTP boundary so the rest of the app only
        // sees domain `Bar` values with normalized timestamps and volume types.
        let mut bars = response
            .data
            .into_iter()
            .filter_map(|bar| bar.into_domain_bar(contract, request.root, request.timeframe))
            .collect::<Vec<_>>();
        bars.sort_by_key(|bar| bar.timestamp);
        if bars.len() > request.limit {
            let skip = bars.len() - request.limit;
            bars.drain(0..skip);
        }
        if bars.is_empty() {
            bail!("IBKR did not return any {} bars for {}", request.timeframe.label(), contract);
        }

        Ok(bars)
    }
}

impl ExecutionSink for IbkrTradingSession {
    fn execute(
        &mut self,
        _recommendation: &TradeRecommendation,
        _context: ExecutionContext<'_>,
    ) -> Result<ExecutionReport> {
        Ok(ExecutionReport::idle(
            "IBKR automatic strategy execution is not implemented yet; use `paper order` for manual routed tests.",
        ))
    }
}

impl crate::TradingSession for IbkrTradingSession {
    fn provider(&self) -> TradingProvider {
        TradingProvider::Ibkr
    }

    fn environment(&self) -> TradingEnvironment {
        self.environment
    }

    fn sync_account(&mut self) -> Result<TradingAccountSnapshot> {
        let _auth_status = self.ensure_authenticated()?;
        let brokerage_accounts = self.brokerage_accounts()?;
        self.ensure_environment_matches(&brokerage_accounts)?;
        let portfolio_accounts = self.portfolio_accounts()?;
        let account_id = self.resolve_account(&brokerage_accounts, &portfolio_accounts)?;
        let ledger = self.ledger(&account_id)?;
        let base_ledger =
            ledger.get("BASE").or_else(|| ledger.values().next()).cloned().unwrap_or_default();
        let positions = self.snapshot_positions(&account_id)?;

        Ok(TradingAccountSnapshot {
            provider: TradingProvider::Ibkr,
            environment: self.environment,
            captured_at: Utc::now(),
            account_id: Some(account_id),
            connected: true,
            cash_balance: base_ledger.cash_balance,
            net_liquidation_value: base_ledger.net_liquidation_value,
            realized_pnl: base_ledger.realized_pnl,
            unrealized_pnl: base_ledger.unrealized_pnl,
            positions,
        })
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrAuthStatus {
    #[serde(default)]
    authenticated: bool,
    #[serde(default)]
    connected: bool,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrBrokerageAccountsResponse {
    #[serde(default)]
    accounts: Vec<String>,
    #[serde(default, rename = "selectedAccount")]
    selected_account: Option<String>,
    #[serde(default, rename = "isPaper")]
    is_paper: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrPortfolioAccount {
    #[serde(default, rename = "accountId")]
    account_id: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrLedgerEntry {
    #[serde(default, rename = "cashbalance")]
    cash_balance: Option<f64>,
    #[serde(default, rename = "netliquidationvalue")]
    net_liquidation_value: Option<f64>,
    #[serde(default, rename = "realizedpnl")]
    realized_pnl: Option<f64>,
    #[serde(default, rename = "unrealizedpnl")]
    unrealized_pnl: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrPositionRecord {
    #[serde(default, rename = "contractDesc")]
    contract_desc: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    position: f64,
    #[serde(default, rename = "avgPrice")]
    avg_price: Option<f64>,
    #[serde(default, rename = "avgCost")]
    avg_cost: Option<f64>,
    #[serde(default, rename = "realizedPnl")]
    realized_pnl: Option<f64>,
    #[serde(default, rename = "unrealizedPnl")]
    unrealized_pnl: Option<f64>,
    #[serde(default)]
    expiry: Option<String>,
    #[serde(default, rename = "assetClass")]
    asset_class: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct IbkrFutureContract {
    conid: i64,
    #[serde(default, deserialize_with = "deserialize_optional_flexible_string")]
    #[serde(rename = "expirationDate")]
    expiration_date: Option<String>,
}

impl IbkrFutureContract {
    fn contract_month(&self) -> Option<ContractMonth> {
        parse_contract_month(self.expiration_date.as_deref(), "")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrHistoricalDataResponse {
    #[serde(default)]
    data: Vec<IbkrHistoricalBar>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct IbkrHistoricalBar {
    #[serde(default, deserialize_with = "deserialize_optional_flexible_i64")]
    t: Option<i64>,
    #[serde(default)]
    o: Option<f64>,
    #[serde(default)]
    h: Option<f64>,
    #[serde(default)]
    l: Option<f64>,
    #[serde(default)]
    c: Option<f64>,
    #[serde(default)]
    v: Option<f64>,
}

impl IbkrHistoricalBar {
    fn into_domain_bar(
        self,
        contract: ContractId,
        root: ContractRoot,
        timeframe: Timeframe,
    ) -> Option<Bar> {
        let timestamp = ibkr_history_timestamp(self.t?)?;
        Some(Bar {
            instrument: InstrumentId::Contract(contract),
            root,
            timeframe,
            timestamp,
            open: self.o?,
            high: self.h?,
            low: self.l?,
            close: self.c?,
            volume: self.v.unwrap_or_default().max(0.0).round() as u64,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
struct IbkrPlaceOrdersRequest {
    orders: Vec<IbkrOrderRequest>,
}

#[derive(Clone, Debug, Serialize)]
struct IbkrOrderRequest {
    #[serde(rename = "acctId")]
    acct_id: String,
    conid: i64,
    #[serde(rename = "manualIndicator")]
    manual_indicator: bool,
    #[serde(rename = "extOperator")]
    ext_operator: String,
    #[serde(rename = "secType")]
    sec_type: String,
    #[serde(rename = "cOID")]
    client_order_id: String,
    #[serde(rename = "orderType")]
    order_type: String,
    side: String,
    tif: String,
    ticker: String,
    quantity: i32,
    referrer: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IbkrOrderSubmission {
    pub account_id: String,
    pub contract: ContractId,
    pub conid: i64,
    pub side: OrderSide,
    pub quantity: i32,
    pub order_id: String,
    pub order_status: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ParsedOrderResponse {
    order_id: Option<String>,
    order_status: Option<String>,
    reply_id: Option<String>,
    messages: Vec<String>,
}

fn parse_order_response(response: Value) -> Result<ParsedOrderResponse> {
    if let Some(error) =
        response.get("error").and_then(Value::as_str).filter(|error| !error.trim().is_empty())
    {
        bail!("IBKR order request failed: {error}");
    }

    let Some(first) = response.as_array().and_then(|items| items.first()) else {
        bail!("IBKR order request returned an unexpected response: {response}");
    };

    if let Some(error) =
        first.get("error").and_then(Value::as_str).filter(|error| !error.trim().is_empty())
    {
        bail!("IBKR order request failed: {error}");
    }

    Ok(ParsedOrderResponse {
        order_id: first.get("order_id").and_then(parse_value_string),
        order_status: first.get("order_status").and_then(Value::as_str).map(str::to_string),
        reply_id: first.get("id").and_then(Value::as_str).map(str::to_string),
        messages: first
            .get("message")
            .and_then(Value::as_array)
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| message.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
    })
}

fn parse_value_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn deserialize_optional_flexible_string<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| parse_value_string(&value)))
}

fn deserialize_optional_flexible_i64<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.and_then(parse_value_i64))
}

fn ibkr_order_side_value(side: OrderSide) -> &'static str {
    match side {
        OrderSide::Buy => "BUY",
        OrderSide::Sell => "SELL",
    }
}

fn parse_value_i64(value: Value) -> Option<i64> {
    match value {
        Value::Number(value) => value.as_i64(),
        Value::String(value) => value.parse::<i64>().ok(),
        _ => None,
    }
}

fn ibkr_history_bar(timeframe: Timeframe) -> &'static str {
    match timeframe {
        Timeframe::OneMinute => "1min",
        Timeframe::FiveMinutes => "5min",
    }
}

fn ibkr_history_period(request: &LiveDataRequest) -> String {
    let bar_minutes = match request.timeframe {
        Timeframe::OneMinute => 1usize,
        Timeframe::FiveMinutes => 5usize,
    };
    let requested_minutes = request.limit.max(1).saturating_add(2).saturating_mul(bar_minutes);

    if requested_minutes <= 30 {
        format!("{requested_minutes}min")
    } else if requested_minutes <= 8 * 60 {
        format!("{}h", div_ceil(requested_minutes, 60))
    } else {
        format!("{}d", div_ceil(requested_minutes, 24 * 60))
    }
}

fn div_ceil(dividend: usize, divisor: usize) -> usize {
    dividend.div_ceil(divisor)
}

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn sanitized_accounts(accounts: &[String]) -> Vec<String> {
    accounts
        .iter()
        .filter_map(|account| normalize_optional_text(Some(account.clone())))
        .collect::<Vec<_>>()
}

fn merge_observed_accounts(
    accessible_accounts: &[String],
    visible_accounts: &[String],
    selected_account: Option<&str>,
) -> Vec<String> {
    let mut observed = Vec::new();

    for account in accessible_accounts.iter().chain(visible_accounts.iter()) {
        if !observed.iter().any(|existing| existing == account) {
            observed.push(account.clone());
        }
    }

    if let Some(selected_account) = selected_account {
        if !observed.iter().any(|existing| existing == selected_account) {
            observed.push(selected_account.to_string());
        }
    }

    observed
}

fn readiness_from_auth_status_error(error: &anyhow::Error) -> Option<IbkrGatewayReadiness> {
    let status = auth_status_http_status(error)?;

    readiness_from_auth_status_http_status(status)
}

fn auth_status_http_status(error: &anyhow::Error) -> Option<StatusCode> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<reqwest::Error>().and_then(reqwest::Error::status))
}

fn readiness_from_auth_status_http_status(status: StatusCode) -> Option<IbkrGatewayReadiness> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            Some(IbkrGatewayReadiness::LoginRequired {
                authenticated: false,
                connected: true,
                message: Some(format!(
                    "gateway reachable, but login is still required ({})",
                    status.as_u16()
                )),
            })
        }
        _ => None,
    }
}

fn contract_exchange(root: ContractRoot) -> &'static str {
    match root {
        ContractRoot::Mes | ContractRoot::Mnq => "CME",
    }
}

fn ibkr_history_timestamp(raw: i64) -> Option<chrono::DateTime<Utc>> {
    if raw >= 1_000_000_000_000 {
        Utc.timestamp_millis_opt(raw).single()
    } else {
        Utc.timestamp_opt(raw, 0).single()
    }
}

fn parse_supported_paper_position(position: IbkrPositionRecord) -> Option<PaperPosition> {
    if position.position.abs() < f64::EPSILON {
        return None;
    }
    if position.asset_class.as_deref() != Some("FUT") {
        return None;
    }

    let contract_label =
        position.contract_desc.as_deref().or(position.description.as_deref()).unwrap_or_default();
    let root = if contract_label.starts_with("MES") {
        ContractRoot::Mes
    } else if contract_label.starts_with("MNQ") {
        ContractRoot::Mnq
    } else {
        return None;
    };
    let month = parse_contract_month(position.expiry.as_deref(), contract_label)?;

    Some(PaperPosition {
        contract: ContractId { root, month },
        side: if position.position.is_sign_negative() {
            PositionSide::Short
        } else {
            PositionSide::Long
        },
        quantity: position.position.abs().round() as i32,
        average_price: position.avg_price.or(position.avg_cost).unwrap_or_default(),
        realized_pnl: position.realized_pnl.unwrap_or_default(),
        unrealized_pnl: position.unrealized_pnl.unwrap_or_default(),
    })
}

fn parse_contract_month(expiry: Option<&str>, contract_label: &str) -> Option<ContractMonth> {
    if let Some(expiry) = expiry {
        let digits =
            expiry.chars().filter(|candidate| candidate.is_ascii_digit()).collect::<String>();
        if digits.len() >= 6 {
            let year = digits.get(0..4)?.parse::<i32>().ok()?;
            let month = digits.get(4..6)?.parse::<u32>().ok()?;
            return Some(ContractMonth { year, month });
        }
    }

    let uppercase = contract_label.to_ascii_uppercase();
    let month = if uppercase.contains("MAR") {
        3
    } else if uppercase.contains("JUN") {
        6
    } else if uppercase.contains("SEP") {
        9
    } else if uppercase.contains("DEC") {
        12
    } else {
        return None;
    };
    let year_fragment = uppercase
        .split_whitespace()
        .find(|segment| {
            segment.len() >= 2 && segment.chars().all(|candidate| candidate.is_ascii_digit())
        })?
        .chars()
        .take(2)
        .collect::<String>();
    let year = 2000 + year_fragment.parse::<i32>().ok()?;

    Some(ContractMonth { year, month })
}

#[cfg(test)]
mod tests {
    use super::{
        IbkrBrokerageAccountsResponse, IbkrGatewayConfig, IbkrGatewayReadiness, IbkrHistoricalBar,
        IbkrLedgerEntry, IbkrPortfolioAccount, IbkrTradingSession, ParsedOrderResponse,
        contract_exchange, ibkr_history_period, ibkr_history_timestamp, normalize_optional_text,
        parse_contract_month, parse_order_response, parse_supported_paper_position,
        readiness_from_auth_status_http_status,
    };
    use reqwest::StatusCode;
    use tradebot_domain::{
        ContractId, ContractMonth, ContractRoot, InstrumentId, OrderSide, PositionSide, Timeframe,
        TradingEnvironment,
    };
    use tradebot_engine::LiveDataRequest;

    #[test]
    fn parses_contract_month_from_expiry_digits() {
        assert_eq!(
            parse_contract_month(Some("20260620"), "MES JUN 26"),
            Some(ContractMonth { year: 2026, month: 6 })
        );
    }

    #[test]
    fn parses_supported_futures_position() {
        let position = parse_supported_paper_position(super::IbkrPositionRecord {
            contract_desc: Some("MES JUN 26".to_string()),
            description: None,
            position: -2.0,
            avg_price: Some(5301.25),
            avg_cost: None,
            realized_pnl: Some(125.0),
            unrealized_pnl: Some(-40.0),
            expiry: Some("20260620".to_string()),
            asset_class: Some("FUT".to_string()),
        })
        .unwrap();

        assert_eq!(position.contract.root, ContractRoot::Mes);
        assert_eq!(position.contract.month, ContractMonth { year: 2026, month: 6 });
        assert_eq!(position.side, PositionSide::Short);
        assert_eq!(position.quantity, 2);
    }

    #[test]
    fn ignores_non_futures_positions() {
        assert!(
            parse_supported_paper_position(super::IbkrPositionRecord {
                contract_desc: Some("SPY".to_string()),
                description: None,
                position: 1.0,
                avg_price: Some(500.0),
                avg_cost: None,
                realized_pnl: Some(0.0),
                unrealized_pnl: Some(0.0),
                expiry: None,
                asset_class: Some("STK".to_string()),
            })
            .is_none()
        );
    }

    #[test]
    fn ledger_defaults_deserialize_cleanly() {
        let ledger = serde_json::from_value::<IbkrLedgerEntry>(serde_json::json!({})).unwrap();
        assert_eq!(ledger.cash_balance, None);
        assert_eq!(ledger.net_liquidation_value, None);
    }

    #[test]
    fn brokerage_accounts_response_reads_selected_account() {
        let response = serde_json::from_value::<IbkrBrokerageAccountsResponse>(serde_json::json!({
            "accounts": ["DU123"],
            "selectedAccount": "DU123",
            "isPaper": true
        }))
        .unwrap();

        assert_eq!(response.selected_account.as_deref(), Some("DU123"));
        assert_eq!(response.is_paper, Some(true));
    }

    #[test]
    fn parses_direct_order_submission_response() {
        let parsed = parse_order_response(serde_json::json!([
            {
                "order_id": "987654321",
                "order_status": "Submitted",
                "encrypt_message": "1"
            }
        ]))
        .unwrap();

        assert_eq!(
            parsed,
            ParsedOrderResponse {
                order_id: Some("987654321".to_string()),
                order_status: Some("Submitted".to_string()),
                reply_id: None,
                messages: Vec::new(),
            }
        );
    }

    #[test]
    fn parses_warning_reply_response() {
        let parsed = parse_order_response(serde_json::json!([
            {
                "id": "warning-123",
                "message": ["Price exceeds precautionary limit"]
            }
        ]))
        .unwrap();

        assert_eq!(
            parsed,
            ParsedOrderResponse {
                order_id: None,
                order_status: None,
                reply_id: Some("warning-123".to_string()),
                messages: vec!["Price exceeds precautionary limit".to_string()],
            }
        );
    }

    #[test]
    fn order_submission_keeps_domain_shape() {
        let submission = super::IbkrOrderSubmission {
            account_id: "DU123".to_string(),
            contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 6 },
            },
            conid: 123,
            side: OrderSide::Buy,
            quantity: 1,
            order_id: "555".to_string(),
            order_status: Some("Submitted".to_string()),
            warnings: vec!["warning".to_string()],
        };

        assert_eq!(submission.side, OrderSide::Buy);
        assert_eq!(submission.contract.to_string(), "MESM26");
    }

    #[test]
    fn derives_supported_history_periods() {
        assert_eq!(
            ibkr_history_period(&LiveDataRequest {
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                limit: 5,
            }),
            "7min"
        );
        assert_eq!(
            ibkr_history_period(&LiveDataRequest {
                root: ContractRoot::Mes,
                timeframe: Timeframe::FiveMinutes,
                limit: 20,
            }),
            "2h"
        );
    }

    #[test]
    fn parses_history_timestamp_from_millis() {
        let timestamp = ibkr_history_timestamp(1_711_977_600_000).unwrap();
        assert_eq!(timestamp.to_rfc3339(), "2024-04-01T13:20:00+00:00");
    }

    #[test]
    fn maps_historical_bar_into_domain_bar() {
        let contract =
            ContractId { root: ContractRoot::Mnq, month: ContractMonth { year: 2026, month: 6 } };
        let bar = IbkrHistoricalBar {
            t: Some(1_711_977_600_000),
            o: Some(18001.0),
            h: Some(18005.0),
            l: Some(17998.5),
            c: Some(18004.25),
            v: Some(12.0),
        }
        .into_domain_bar(contract, ContractRoot::Mnq, Timeframe::OneMinute)
        .unwrap();

        assert_eq!(bar.instrument, InstrumentId::Contract(contract));
        assert_eq!(bar.close, 18004.25);
        assert_eq!(bar.volume, 12);
    }

    #[test]
    fn maps_supported_contract_exchange() {
        assert_eq!(contract_exchange(ContractRoot::Mes), "CME");
        assert_eq!(contract_exchange(ContractRoot::Mnq), "CME");
    }

    #[test]
    fn normalizes_optional_text_for_gateway_metadata() {
        assert_eq!(
            normalize_optional_text(Some("  DU123  ".to_string())),
            Some("DU123".to_string())
        );
        assert_eq!(normalize_optional_text(Some("   ".to_string())), None);
        assert_eq!(normalize_optional_text(None), None);
    }

    #[test]
    fn probe_account_context_requires_account_evidence() {
        let session =
            IbkrTradingSession::new(IbkrGatewayConfig::default(), TradingEnvironment::Paper)
                .expect("session");

        let readiness = session
            .probe_account_context(
                &IbkrBrokerageAccountsResponse {
                    accounts: Vec::new(),
                    selected_account: None,
                    is_paper: Some(true),
                },
                &[],
            )
            .expect_err("missing account evidence should not report ready");

        assert_eq!(
            readiness,
            IbkrGatewayReadiness::AuthenticatedUnknownContext {
                details: "IBKR authenticated, but the gateway did not return any account visibility or selection data.".to_string(),
            }
        );
    }

    #[test]
    fn probe_account_context_flags_configured_account_mismatch() {
        let mut config = IbkrGatewayConfig::default();
        config.account_id = Some("DU999".to_string());
        let session = IbkrTradingSession::new(config, TradingEnvironment::Paper).expect("session");

        let readiness = session
            .probe_account_context(
                &IbkrBrokerageAccountsResponse {
                    accounts: vec!["DU111".to_string()],
                    selected_account: Some("DU111".to_string()),
                    is_paper: Some(true),
                },
                &[IbkrPortfolioAccount { account_id: "DU111".to_string() }],
            )
            .expect_err("configured account mismatch should not report ready");

        assert_eq!(
            readiness,
            IbkrGatewayReadiness::AccountMismatch {
                configured_account: "DU999".to_string(),
                observed_accounts: vec!["DU111".to_string()],
            }
        );
    }

    #[test]
    fn probe_environment_mismatch_detects_live_login_for_paper_session() {
        let session =
            IbkrTradingSession::new(IbkrGatewayConfig::default(), TradingEnvironment::Paper)
                .expect("session");

        let readiness = session
            .probe_environment_mismatch(&IbkrBrokerageAccountsResponse {
                accounts: vec!["DU111".to_string()],
                selected_account: Some("DU111".to_string()),
                is_paper: Some(false),
            })
            .expect("wrong environment should be detected");

        assert_eq!(
            readiness,
            IbkrGatewayReadiness::WrongEnvironment {
                expected: TradingEnvironment::Paper,
                actual: TradingEnvironment::Live,
            }
        );
    }

    #[test]
    fn auth_status_forbidden_maps_to_login_required() {
        let readiness = readiness_from_auth_status_http_status(StatusCode::FORBIDDEN)
            .expect("forbidden should still be treated as login required");

        assert_eq!(
            readiness,
            IbkrGatewayReadiness::LoginRequired {
                authenticated: false,
                connected: true,
                message: Some("gateway reachable, but login is still required (403)".to_string()),
            }
        );
    }
}
