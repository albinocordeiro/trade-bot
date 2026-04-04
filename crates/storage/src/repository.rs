use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use tradebot_backtest::BacktestReport;
use tradebot_domain::{
    Bar, ContractRoot, InstrumentId, NotificationMessage, NotificationReceipt,
    PaperTradingEventLevel, PaperTradingProvider, PaperTradingSessionStatus, SignalCardPayload,
    SimulationSettings, Timeframe, TradingEnvironment,
};
use tradebot_engine::{HistoricalDataRequest, HistoricalDataSource};

#[derive(Clone, Debug, PartialEq)]
pub struct StoredRunSummary {
    pub name: String,
    pub created_at: String,
    pub run_kind: String,
    pub run_group: Option<String>,
    pub run_rank: Option<usize>,
    pub strategy_name: String,
    pub root: String,
    pub timeframe: String,
    pub start_at: String,
    pub end_at: String,
    pub processed_bars: usize,
    pub realized_pnl: f64,
    pub gross_realized_pnl: f64,
    pub unrealized_pnl: f64,
    pub commissions_paid: f64,
    pub max_drawdown: f64,
    pub generated_signals: usize,
    pub closed_trades: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredOptimizedStrategyResult {
    pub recorded_at: String,
    pub strategy_name: String,
    pub strategy_signature: String,
    pub strategy_config_json: String,
    pub simulation_settings_json: String,
    pub optimization_mode: String,
    pub optimization_objective: String,
    pub root: String,
    pub timeframe: String,
    pub test_start_at: String,
    pub test_end_at: String,
    pub validation_score: f64,
    pub validation_objective_value: f64,
    pub test_objective_value: f64,
    pub test_realized_pnl: f64,
    pub test_gross_realized_pnl: f64,
    pub test_commissions_paid: f64,
    pub test_max_drawdown: f64,
    pub test_closed_trades: usize,
    pub test_generated_signals: usize,
    pub test_blocked_signals: usize,
    pub test_win_rate: f64,
    pub test_profit_factor: f64,
    pub test_expectancy: f64,
    pub test_average_trade_net_pnl: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizedStrategyResultRecord {
    pub strategy_name: String,
    pub strategy_signature: String,
    pub strategy_config_json: String,
    pub simulation_settings_json: String,
    pub optimization_mode: String,
    pub optimization_objective: String,
    pub root: String,
    pub timeframe: String,
    pub test_start_at: String,
    pub test_end_at: String,
    pub validation_score: f64,
    pub validation_objective_value: f64,
    pub test_objective_value: f64,
    pub test_realized_pnl: f64,
    pub test_gross_realized_pnl: f64,
    pub test_commissions_paid: f64,
    pub test_max_drawdown: f64,
    pub test_closed_trades: usize,
    pub test_generated_signals: usize,
    pub test_blocked_signals: usize,
    pub test_win_rate: f64,
    pub test_profit_factor: f64,
    pub test_expectancy: f64,
    pub test_average_trade_net_pnl: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredOptimizerGenerationRecord {
    pub recorded_at: String,
    pub session_key: String,
    pub strategy_name: String,
    pub optimization_mode: String,
    pub optimization_objective: String,
    pub root: String,
    pub timeframe: String,
    pub request_start_at: String,
    pub request_end_at: String,
    pub generation: usize,
    pub generation_budget: usize,
    pub survivor_budget: usize,
    pub total_evaluations: usize,
    pub best_validation_score: f64,
    pub median_validation_score: f64,
    pub best_validation_objective: f64,
    pub incumbent_validation_score: f64,
    pub incumbent_strategy_signature: String,
    pub incumbent_config_json: String,
    pub incumbent_validation_realized_pnl: f64,
    pub incumbent_validation_closed_trades: usize,
    pub incumbent_validation_run_name: String,
    pub incumbent_test_realized_pnl: f64,
    pub incumbent_test_closed_trades: usize,
    pub incumbent_test_generated_signals: usize,
    pub incumbent_test_blocked_signals: usize,
    pub incumbent_test_profit_factor: f64,
    pub incumbent_test_expectancy: f64,
    pub incumbent_test_average_trade_net_pnl: f64,
    pub incumbent_test_run_name: String,
    pub incumbent_test_trade_preview_json: String,
    pub incumbent_test_recent_signals_json: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizerGenerationRecord {
    pub session_key: String,
    pub strategy_name: String,
    pub optimization_mode: String,
    pub optimization_objective: String,
    pub root: String,
    pub timeframe: String,
    pub request_start_at: String,
    pub request_end_at: String,
    pub generation: usize,
    pub generation_budget: usize,
    pub survivor_budget: usize,
    pub total_evaluations: usize,
    pub best_validation_score: f64,
    pub median_validation_score: f64,
    pub best_validation_objective: f64,
    pub incumbent_validation_score: f64,
    pub incumbent_strategy_signature: String,
    pub incumbent_config_json: String,
    pub incumbent_validation_realized_pnl: f64,
    pub incumbent_validation_closed_trades: usize,
    pub incumbent_validation_run_name: String,
    pub incumbent_test_realized_pnl: f64,
    pub incumbent_test_closed_trades: usize,
    pub incumbent_test_generated_signals: usize,
    pub incumbent_test_blocked_signals: usize,
    pub incumbent_test_profit_factor: f64,
    pub incumbent_test_expectancy: f64,
    pub incumbent_test_average_trade_net_pnl: f64,
    pub incumbent_test_run_name: String,
    pub incumbent_test_trade_preview_json: String,
    pub incumbent_test_recent_signals_json: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredPaperTradingSession {
    pub id: i64,
    pub created_at: String,
    pub updated_at: String,
    pub status: PaperTradingSessionStatus,
    pub provider: PaperTradingProvider,
    pub environment: TradingEnvironment,
    pub market_data_source: String,
    pub strategy_name: String,
    pub strategy_signature: String,
    pub strategy_config_json: String,
    pub simulation_settings_json: String,
    pub optimization_mode: String,
    pub optimization_objective: String,
    pub root: String,
    pub timeframe: String,
    pub selected_recorded_at: String,
    pub selected_test_start_at: String,
    pub selected_test_end_at: String,
    pub started_at: Option<String>,
    pub stopped_at: Option<String>,
    pub latest_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperTradingSessionRecord {
    pub status: PaperTradingSessionStatus,
    pub provider: PaperTradingProvider,
    pub environment: TradingEnvironment,
    pub market_data_source: String,
    pub strategy_name: String,
    pub strategy_signature: String,
    pub strategy_config_json: String,
    pub simulation_settings_json: String,
    pub optimization_mode: String,
    pub optimization_objective: String,
    pub root: String,
    pub timeframe: String,
    pub selected_recorded_at: String,
    pub selected_test_start_at: String,
    pub selected_test_end_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredPaperTradingSessionEvent {
    pub session_id: i64,
    pub recorded_at: String,
    pub level: PaperTradingEventLevel,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OperatorSnapshot {
    pub last_run: Option<StoredRunSummary>,
    pub recent_runs: Vec<StoredRunSummary>,
    pub strategy_leaderboard: Vec<StoredOptimizedStrategyResult>,
    pub paper_trading_sessions: Vec<StoredPaperTradingSession>,
    pub signal_cards: Vec<StoredSignalCard>,
    pub stored_market_events: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredSignalCard {
    pub recorded_at: String,
    pub channel: String,
    pub status: String,
    pub card: SignalCardPayload,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredMarketBar {
    pub source: String,
    pub vendor_symbol: String,
    pub raw_payload: String,
    pub bar: Bar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarketDataRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BacktestRunMetadata {
    pub strategy_name: String,
    pub request: HistoricalDataRequest,
    pub simulation_settings: SimulationSettings,
    pub strategy_settings_json: String,
    pub run_kind: String,
    pub run_group: Option<String>,
    pub run_rank: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredTradeRecord {
    pub entry_time: String,
    pub exit_time: String,
    pub contract: String,
    pub side: String,
    pub quantity: i32,
    pub entry_price: f64,
    pub exit_price: f64,
    pub gross_realized_pnl: f64,
    pub commissions_paid: f64,
    pub realized_pnl: f64,
    pub exit_reason: String,
}

pub struct SqliteRepository {
    connection: Connection,
}

pub struct SqliteHistoricalSource<'a> {
    repository: &'a SqliteRepository,
    source: &'a str,
}

impl HistoricalDataSource for SqliteHistoricalSource<'_> {
    fn load_bars(&self, request: &HistoricalDataRequest) -> Result<Vec<Bar>> {
        self.repository.load_market_bars(
            self.source,
            request.root,
            request.timeframe,
            request.start,
            request.end,
        )
    }
}

impl SqliteRepository {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        let connection = Connection::open(path)?;
        let repository = Self { connection };
        repository.init()?;
        Ok(repository)
    }

    pub fn historical_source<'a>(&'a self, source: &'a str) -> SqliteHistoricalSource<'a> {
        SqliteHistoricalSource { repository: self, source }
    }

    pub fn upsert_market_bar(&self, stored: &StoredMarketBar) -> Result<()> {
        self.connection.execute(
            r#"
            INSERT INTO market_events (
                source, vendor_symbol, timeframe, recorded_at, symbol, raw_payload,
                normalized_timestamp, normalized_open, normalized_high, normalized_low,
                normalized_close, normalized_volume
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(source, vendor_symbol, timeframe, normalized_timestamp) DO UPDATE SET
                raw_payload = excluded.raw_payload,
                normalized_open = excluded.normalized_open,
                normalized_high = excluded.normalized_high,
                normalized_low = excluded.normalized_low,
                normalized_close = excluded.normalized_close,
                normalized_volume = excluded.normalized_volume,
                recorded_at = excluded.recorded_at
            "#,
            params![
                stored.source,
                stored.vendor_symbol,
                stored.bar.timeframe.label(),
                Utc::now().to_rfc3339(),
                stored.bar.root.as_str(),
                stored.raw_payload,
                stored.bar.timestamp.to_rfc3339(),
                stored.bar.open,
                stored.bar.high,
                stored.bar.low,
                stored.bar.close,
                stored.bar.volume as i64
            ],
        )?;

        Ok(())
    }

    pub fn load_market_bars(
        &self,
        source: &str,
        root: ContractRoot,
        timeframe: Timeframe,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<Bar>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT normalized_timestamp, normalized_open, normalized_high, normalized_low,
                   normalized_close, normalized_volume
            FROM market_events
            WHERE source = ?1
              AND symbol = ?2
              AND timeframe = ?3
              AND normalized_timestamp >= ?4
              AND normalized_timestamp <= ?5
            ORDER BY normalized_timestamp ASC
            "#,
        )?;

        statement
            .query_map(
                params![
                    source,
                    root.as_str(),
                    timeframe.label(),
                    start.to_rfc3339(),
                    end.to_rfc3339()
                ],
                |row| {
                    let timestamp: String = row.get(0)?;
                    let parsed = DateTime::parse_from_rfc3339(&timestamp)
                        .map(|value| value.with_timezone(&Utc))
                        .map_err(to_sql_error)?;
                    Ok(Bar {
                        instrument: InstrumentId::Continuous(root),
                        root,
                        timeframe,
                        timestamp: parsed,
                        open: row.get(1)?,
                        high: row.get(2)?,
                        low: row.get(3)?,
                        close: row.get(4)?,
                        volume: row.get::<_, i64>(5)? as u64,
                    })
                },
            )?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn market_data_range(
        &self,
        source: &str,
        root: ContractRoot,
        timeframe: Timeframe,
    ) -> Result<Option<MarketDataRange>> {
        let row = self
            .connection
            .query_row(
                r#"
                SELECT MIN(normalized_timestamp), MAX(normalized_timestamp)
                FROM market_events
                WHERE source = ?1 AND symbol = ?2 AND timeframe = ?3
                "#,
                params![source, root.as_str(), timeframe.label()],
                |row| {
                    let start: Option<String> = row.get(0)?;
                    let end: Option<String> = row.get(1)?;
                    Ok((start, end))
                },
            )
            .optional()?;

        let Some((Some(start), Some(end))) = row else {
            return Ok(None);
        };

        Ok(Some(MarketDataRange {
            start: DateTime::parse_from_rfc3339(&start)?.with_timezone(&Utc),
            end: DateTime::parse_from_rfc3339(&end)?.with_timezone(&Utc),
        }))
    }

    pub fn record_backtest_run(
        &self,
        name: &str,
        report: &BacktestReport,
        metadata: &BacktestRunMetadata,
    ) -> Result<StoredRunSummary> {
        let created_at = Utc::now().to_rfc3339();
        self.connection.execute(
            r#"
            INSERT INTO backtest_runs (
                name, created_at, processed_bars, generated_signals, blocked_signals,
                executed_orders, closed_trades, gross_realized_pnl, realized_pnl, unrealized_pnl,
                commissions_paid, max_drawdown, open_position, strategy_name, root, timeframe,
                start_at, end_at, simulation_settings_json, strategy_settings_json,
                run_kind, run_group, run_rank
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)
            "#,
            params![
                name,
                created_at,
                report.metrics.processed_bars as i64,
                report.metrics.generated_signals as i64,
                report.metrics.blocked_signals as i64,
                report.metrics.executed_orders as i64,
                report.metrics.closed_trades as i64,
                report.metrics.gross_realized_pnl,
                report.metrics.realized_pnl,
                report.metrics.unrealized_pnl,
                report.metrics.commissions_paid,
                report.metrics.max_drawdown,
                report.open_position.as_ref().map(|position| position.contract.to_string()),
                metadata.strategy_name,
                metadata.request.root.as_str(),
                metadata.request.timeframe.label(),
                metadata.request.start.to_rfc3339(),
                metadata.request.end.to_rfc3339(),
                serde_json::to_string(&metadata.simulation_settings)?,
                metadata.strategy_settings_json,
                metadata.run_kind,
                metadata.run_group,
                metadata.run_rank.map(|rank| rank as i64),
            ],
        )?;
        let run_id = self.connection.last_insert_rowid();

        for recommendation in &report.recommendations {
            self.connection.execute(
                r#"
                INSERT INTO recommendations (run_id, generated_at, contract, side, allowed, notes)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
                params![
                    run_id,
                    recommendation.generated_at.to_rfc3339(),
                    recommendation.contract,
                    format!("{:?}", recommendation.side),
                    recommendation.allowed as i32,
                    recommendation.notes.join(" | "),
                ],
            )?;
        }

        for trade in &report.trades {
            self.connection.execute(
                r#"
                INSERT INTO executed_trades (
                    run_id, entry_time, exit_time, contract, side, quantity, entry_price, exit_price,
                    gross_realized_pnl, commissions_paid, realized_pnl, exit_reason
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                "#,
                params![
                    run_id,
                    trade.entry_time.to_rfc3339(),
                    trade.exit_time.to_rfc3339(),
                    trade.contract,
                    format!("{:?}", trade.side),
                    trade.quantity,
                    trade.entry_price,
                    trade.exit_price,
                    trade.gross_realized_pnl,
                    trade.commissions_paid,
                    trade.realized_pnl,
                    trade.exit_reason,
                ],
            )?;
        }

        Ok(StoredRunSummary {
            name: name.to_string(),
            created_at,
            run_kind: metadata.run_kind.clone(),
            run_group: metadata.run_group.clone(),
            run_rank: metadata.run_rank,
            strategy_name: metadata.strategy_name.clone(),
            root: metadata.request.root.as_str().to_string(),
            timeframe: metadata.request.timeframe.label().to_string(),
            start_at: metadata.request.start.to_rfc3339(),
            end_at: metadata.request.end.to_rfc3339(),
            processed_bars: report.metrics.processed_bars,
            realized_pnl: report.metrics.realized_pnl,
            gross_realized_pnl: report.metrics.gross_realized_pnl,
            unrealized_pnl: report.metrics.unrealized_pnl,
            commissions_paid: report.metrics.commissions_paid,
            max_drawdown: report.metrics.max_drawdown,
            generated_signals: report.metrics.generated_signals,
            closed_trades: report.metrics.closed_trades,
        })
    }

    pub fn load_run_trades(&self, run_name: &str) -> Result<Vec<StoredTradeRecord>> {
        let Some(run_id) = self
            .connection
            .query_row(
                "SELECT id FROM backtest_runs WHERE name = ?1 ORDER BY id DESC LIMIT 1",
                params![run_name],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(Vec::new());
        };

        let mut statement = self.connection.prepare(
            r#"
            SELECT entry_time, exit_time, contract, side, quantity, entry_price, exit_price,
                   gross_realized_pnl, commissions_paid, realized_pnl, exit_reason
            FROM executed_trades
            WHERE run_id = ?1
            ORDER BY id ASC
            "#,
        )?;

        statement
            .query_map(params![run_id], |row| {
                Ok(StoredTradeRecord {
                    entry_time: row.get(0)?,
                    exit_time: row.get(1)?,
                    contract: row.get(2)?,
                    side: row.get(3)?,
                    quantity: row.get(4)?,
                    entry_price: row.get(5)?,
                    exit_price: row.get(6)?,
                    gross_realized_pnl: row.get(7)?,
                    commissions_paid: row.get(8)?,
                    realized_pnl: row.get(9)?,
                    exit_reason: row.get(10)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn load_recent_runs(&self, limit: usize) -> Result<Vec<StoredRunSummary>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT
                name, created_at, run_kind, run_group, run_rank, strategy_name, root, timeframe,
                start_at, end_at, processed_bars, realized_pnl, gross_realized_pnl, unrealized_pnl,
                commissions_paid, max_drawdown, generated_signals, closed_trades
            FROM backtest_runs
            ORDER BY id DESC
            LIMIT ?1
            "#,
        )?;

        statement
            .query_map(params![limit as i64], |row| {
                Ok(StoredRunSummary {
                    name: row.get(0)?,
                    created_at: row.get(1)?,
                    run_kind: row.get(2)?,
                    run_group: row.get(3)?,
                    run_rank: row.get::<_, Option<i64>>(4)?.map(|value| value as usize),
                    strategy_name: row.get(5)?,
                    root: row.get(6)?,
                    timeframe: row.get(7)?,
                    start_at: row.get(8)?,
                    end_at: row.get(9)?,
                    processed_bars: row.get::<_, i64>(10)? as usize,
                    realized_pnl: row.get(11)?,
                    gross_realized_pnl: row.get(12)?,
                    unrealized_pnl: row.get(13)?,
                    commissions_paid: row.get(14)?,
                    max_drawdown: row.get(15)?,
                    generated_signals: row.get::<_, i64>(16)? as usize,
                    closed_trades: row.get::<_, i64>(17)? as usize,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn upsert_optimized_strategy_result(
        &self,
        record: &OptimizedStrategyResultRecord,
    ) -> Result<StoredOptimizedStrategyResult> {
        let recorded_at = Utc::now().to_rfc3339();
        self.connection.execute(
            r#"
            INSERT INTO optimized_strategy_results (
                recorded_at, strategy_name, strategy_signature, strategy_config_json,
                simulation_settings_json, optimization_mode, optimization_objective,
                root, timeframe, test_start_at, test_end_at,
                validation_score, validation_objective_value, test_objective_value,
                test_realized_pnl, test_gross_realized_pnl, test_commissions_paid, test_max_drawdown,
                test_closed_trades, test_generated_signals, test_blocked_signals,
                test_win_rate, test_profit_factor, test_expectancy, test_average_trade_net_pnl
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)
            ON CONFLICT(
                strategy_signature, simulation_settings_json, root, timeframe, test_start_at, test_end_at
            ) DO UPDATE SET
                recorded_at = excluded.recorded_at,
                strategy_name = excluded.strategy_name,
                strategy_config_json = excluded.strategy_config_json,
                optimization_mode = excluded.optimization_mode,
                optimization_objective = excluded.optimization_objective,
                validation_score = excluded.validation_score,
                validation_objective_value = excluded.validation_objective_value,
                test_objective_value = excluded.test_objective_value,
                test_realized_pnl = excluded.test_realized_pnl,
                test_gross_realized_pnl = excluded.test_gross_realized_pnl,
                test_commissions_paid = excluded.test_commissions_paid,
                test_max_drawdown = excluded.test_max_drawdown,
                test_closed_trades = excluded.test_closed_trades,
                test_generated_signals = excluded.test_generated_signals,
                test_blocked_signals = excluded.test_blocked_signals,
                test_win_rate = excluded.test_win_rate,
                test_profit_factor = excluded.test_profit_factor,
                test_expectancy = excluded.test_expectancy,
                test_average_trade_net_pnl = excluded.test_average_trade_net_pnl
            "#,
            params![
                recorded_at,
                record.strategy_name,
                record.strategy_signature,
                record.strategy_config_json,
                record.simulation_settings_json,
                record.optimization_mode,
                record.optimization_objective,
                record.root,
                record.timeframe,
                record.test_start_at,
                record.test_end_at,
                record.validation_score,
                record.validation_objective_value,
                record.test_objective_value,
                record.test_realized_pnl,
                record.test_gross_realized_pnl,
                record.test_commissions_paid,
                record.test_max_drawdown,
                record.test_closed_trades as i64,
                record.test_generated_signals as i64,
                record.test_blocked_signals as i64,
                record.test_win_rate,
                record.test_profit_factor,
                record.test_expectancy,
                record.test_average_trade_net_pnl,
            ],
        )?;

        Ok(StoredOptimizedStrategyResult {
            recorded_at,
            strategy_name: record.strategy_name.clone(),
            strategy_signature: record.strategy_signature.clone(),
            strategy_config_json: record.strategy_config_json.clone(),
            simulation_settings_json: record.simulation_settings_json.clone(),
            optimization_mode: record.optimization_mode.clone(),
            optimization_objective: record.optimization_objective.clone(),
            root: record.root.clone(),
            timeframe: record.timeframe.clone(),
            test_start_at: record.test_start_at.clone(),
            test_end_at: record.test_end_at.clone(),
            validation_score: record.validation_score,
            validation_objective_value: record.validation_objective_value,
            test_objective_value: record.test_objective_value,
            test_realized_pnl: record.test_realized_pnl,
            test_gross_realized_pnl: record.test_gross_realized_pnl,
            test_commissions_paid: record.test_commissions_paid,
            test_max_drawdown: record.test_max_drawdown,
            test_closed_trades: record.test_closed_trades,
            test_generated_signals: record.test_generated_signals,
            test_blocked_signals: record.test_blocked_signals,
            test_win_rate: record.test_win_rate,
            test_profit_factor: record.test_profit_factor,
            test_expectancy: record.test_expectancy,
            test_average_trade_net_pnl: record.test_average_trade_net_pnl,
        })
    }

    pub fn load_top_optimized_strategy_results(
        &self,
        limit: usize,
    ) -> Result<Vec<StoredOptimizedStrategyResult>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT
                recorded_at, strategy_name, strategy_signature, strategy_config_json,
                simulation_settings_json, optimization_mode, optimization_objective,
                root, timeframe, test_start_at, test_end_at,
                validation_score, validation_objective_value, test_objective_value,
                test_realized_pnl, test_gross_realized_pnl, test_commissions_paid, test_max_drawdown,
                test_closed_trades, test_generated_signals, test_blocked_signals,
                test_win_rate, test_profit_factor, test_expectancy, test_average_trade_net_pnl
            FROM optimized_strategy_results
            ORDER BY test_realized_pnl DESC, test_profit_factor DESC, validation_score DESC, recorded_at DESC
            LIMIT ?1
            "#,
        )?;

        statement
            .query_map(params![limit as i64], |row| {
                Ok(StoredOptimizedStrategyResult {
                    recorded_at: row.get(0)?,
                    strategy_name: row.get(1)?,
                    strategy_signature: row.get(2)?,
                    strategy_config_json: row.get(3)?,
                    simulation_settings_json: row.get(4)?,
                    optimization_mode: row.get(5)?,
                    optimization_objective: row.get(6)?,
                    root: row.get(7)?,
                    timeframe: row.get(8)?,
                    test_start_at: row.get(9)?,
                    test_end_at: row.get(10)?,
                    validation_score: row.get(11)?,
                    validation_objective_value: row.get(12)?,
                    test_objective_value: row.get(13)?,
                    test_realized_pnl: row.get(14)?,
                    test_gross_realized_pnl: row.get(15)?,
                    test_commissions_paid: row.get(16)?,
                    test_max_drawdown: row.get(17)?,
                    test_closed_trades: row.get::<_, i64>(18)? as usize,
                    test_generated_signals: row.get::<_, i64>(19)? as usize,
                    test_blocked_signals: row.get::<_, i64>(20)? as usize,
                    test_win_rate: row.get(21)?,
                    test_profit_factor: row.get(22)?,
                    test_expectancy: row.get(23)?,
                    test_average_trade_net_pnl: row.get(24)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn load_optimized_strategy_result_by_signature(
        &self,
        strategy_signature: &str,
    ) -> Result<Option<StoredOptimizedStrategyResult>> {
        self.connection
            .query_row(
                r#"
                SELECT
                    recorded_at, strategy_name, strategy_signature, strategy_config_json,
                    simulation_settings_json, optimization_mode, optimization_objective,
                    root, timeframe, test_start_at, test_end_at,
                    validation_score, validation_objective_value, test_objective_value,
                    test_realized_pnl, test_gross_realized_pnl, test_commissions_paid, test_max_drawdown,
                    test_closed_trades, test_generated_signals, test_blocked_signals,
                    test_win_rate, test_profit_factor, test_expectancy, test_average_trade_net_pnl
                FROM optimized_strategy_results
                WHERE strategy_signature = ?1
                ORDER BY recorded_at DESC
                LIMIT 1
                "#,
                params![strategy_signature],
                |row| {
                    Ok(StoredOptimizedStrategyResult {
                        recorded_at: row.get(0)?,
                        strategy_name: row.get(1)?,
                        strategy_signature: row.get(2)?,
                        strategy_config_json: row.get(3)?,
                        simulation_settings_json: row.get(4)?,
                        optimization_mode: row.get(5)?,
                        optimization_objective: row.get(6)?,
                        root: row.get(7)?,
                        timeframe: row.get(8)?,
                        test_start_at: row.get(9)?,
                        test_end_at: row.get(10)?,
                        validation_score: row.get(11)?,
                        validation_objective_value: row.get(12)?,
                        test_objective_value: row.get(13)?,
                        test_realized_pnl: row.get(14)?,
                        test_gross_realized_pnl: row.get(15)?,
                        test_commissions_paid: row.get(16)?,
                        test_max_drawdown: row.get(17)?,
                        test_closed_trades: row.get::<_, i64>(18)? as usize,
                        test_generated_signals: row.get::<_, i64>(19)? as usize,
                        test_blocked_signals: row.get::<_, i64>(20)? as usize,
                        test_win_rate: row.get(21)?,
                        test_profit_factor: row.get(22)?,
                        test_expectancy: row.get(23)?,
                        test_average_trade_net_pnl: row.get(24)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn record_optimizer_generation(
        &self,
        record: &OptimizerGenerationRecord,
    ) -> Result<StoredOptimizerGenerationRecord> {
        let recorded_at = Utc::now().to_rfc3339();
        self.connection.execute(
            r#"
            INSERT INTO optimizer_generation_history (
                recorded_at, session_key, strategy_name, optimization_mode, optimization_objective,
                root, timeframe, request_start_at, request_end_at,
                generation, generation_budget, survivor_budget, total_evaluations,
                best_validation_score, median_validation_score, best_validation_objective,
                incumbent_validation_score, incumbent_strategy_signature, incumbent_config_json,
                incumbent_validation_realized_pnl, incumbent_validation_closed_trades,
                incumbent_validation_run_name, incumbent_test_realized_pnl,
                incumbent_test_closed_trades, incumbent_test_generated_signals,
                incumbent_test_blocked_signals, incumbent_test_profit_factor,
                incumbent_test_expectancy, incumbent_test_average_trade_net_pnl,
                incumbent_test_run_name, incumbent_test_trade_preview_json,
                incumbent_test_recent_signals_json
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9,
                ?10, ?11, ?12, ?13,
                ?14, ?15, ?16,
                ?17, ?18, ?19,
                ?20, ?21, ?22, ?23,
                ?24, ?25, ?26,
                ?27, ?28, ?29,
                ?30, ?31, ?32
            )
            ON CONFLICT(session_key, generation) DO UPDATE SET
                recorded_at = excluded.recorded_at,
                strategy_name = excluded.strategy_name,
                optimization_mode = excluded.optimization_mode,
                optimization_objective = excluded.optimization_objective,
                root = excluded.root,
                timeframe = excluded.timeframe,
                request_start_at = excluded.request_start_at,
                request_end_at = excluded.request_end_at,
                generation_budget = excluded.generation_budget,
                survivor_budget = excluded.survivor_budget,
                total_evaluations = excluded.total_evaluations,
                best_validation_score = excluded.best_validation_score,
                median_validation_score = excluded.median_validation_score,
                best_validation_objective = excluded.best_validation_objective,
                incumbent_validation_score = excluded.incumbent_validation_score,
                incumbent_strategy_signature = excluded.incumbent_strategy_signature,
                incumbent_config_json = excluded.incumbent_config_json,
                incumbent_validation_realized_pnl = excluded.incumbent_validation_realized_pnl,
                incumbent_validation_closed_trades = excluded.incumbent_validation_closed_trades,
                incumbent_validation_run_name = excluded.incumbent_validation_run_name,
                incumbent_test_realized_pnl = excluded.incumbent_test_realized_pnl,
                incumbent_test_closed_trades = excluded.incumbent_test_closed_trades,
                incumbent_test_generated_signals = excluded.incumbent_test_generated_signals,
                incumbent_test_blocked_signals = excluded.incumbent_test_blocked_signals,
                incumbent_test_profit_factor = excluded.incumbent_test_profit_factor,
                incumbent_test_expectancy = excluded.incumbent_test_expectancy,
                incumbent_test_average_trade_net_pnl = excluded.incumbent_test_average_trade_net_pnl,
                incumbent_test_run_name = excluded.incumbent_test_run_name,
                incumbent_test_trade_preview_json = excluded.incumbent_test_trade_preview_json,
                incumbent_test_recent_signals_json = excluded.incumbent_test_recent_signals_json
            "#,
            params![
                recorded_at,
                record.session_key,
                record.strategy_name,
                record.optimization_mode,
                record.optimization_objective,
                record.root,
                record.timeframe,
                record.request_start_at,
                record.request_end_at,
                record.generation as i64,
                record.generation_budget as i64,
                record.survivor_budget as i64,
                record.total_evaluations as i64,
                record.best_validation_score,
                record.median_validation_score,
                record.best_validation_objective,
                record.incumbent_validation_score,
                record.incumbent_strategy_signature,
                record.incumbent_config_json,
                record.incumbent_validation_realized_pnl,
                record.incumbent_validation_closed_trades as i64,
                record.incumbent_validation_run_name,
                record.incumbent_test_realized_pnl,
                record.incumbent_test_closed_trades as i64,
                record.incumbent_test_generated_signals as i64,
                record.incumbent_test_blocked_signals as i64,
                record.incumbent_test_profit_factor,
                record.incumbent_test_expectancy,
                record.incumbent_test_average_trade_net_pnl,
                record.incumbent_test_run_name,
                record.incumbent_test_trade_preview_json,
                record.incumbent_test_recent_signals_json,
            ],
        )?;

        Ok(StoredOptimizerGenerationRecord {
            recorded_at,
            session_key: record.session_key.clone(),
            strategy_name: record.strategy_name.clone(),
            optimization_mode: record.optimization_mode.clone(),
            optimization_objective: record.optimization_objective.clone(),
            root: record.root.clone(),
            timeframe: record.timeframe.clone(),
            request_start_at: record.request_start_at.clone(),
            request_end_at: record.request_end_at.clone(),
            generation: record.generation,
            generation_budget: record.generation_budget,
            survivor_budget: record.survivor_budget,
            total_evaluations: record.total_evaluations,
            best_validation_score: record.best_validation_score,
            median_validation_score: record.median_validation_score,
            best_validation_objective: record.best_validation_objective,
            incumbent_validation_score: record.incumbent_validation_score,
            incumbent_strategy_signature: record.incumbent_strategy_signature.clone(),
            incumbent_config_json: record.incumbent_config_json.clone(),
            incumbent_validation_realized_pnl: record.incumbent_validation_realized_pnl,
            incumbent_validation_closed_trades: record.incumbent_validation_closed_trades,
            incumbent_validation_run_name: record.incumbent_validation_run_name.clone(),
            incumbent_test_realized_pnl: record.incumbent_test_realized_pnl,
            incumbent_test_closed_trades: record.incumbent_test_closed_trades,
            incumbent_test_generated_signals: record.incumbent_test_generated_signals,
            incumbent_test_blocked_signals: record.incumbent_test_blocked_signals,
            incumbent_test_profit_factor: record.incumbent_test_profit_factor,
            incumbent_test_expectancy: record.incumbent_test_expectancy,
            incumbent_test_average_trade_net_pnl: record.incumbent_test_average_trade_net_pnl,
            incumbent_test_run_name: record.incumbent_test_run_name.clone(),
            incumbent_test_trade_preview_json: record.incumbent_test_trade_preview_json.clone(),
            incumbent_test_recent_signals_json: record.incumbent_test_recent_signals_json.clone(),
        })
    }

    pub fn load_optimizer_generation_history(
        &self,
        session_key: &str,
        limit: usize,
    ) -> Result<Vec<StoredOptimizerGenerationRecord>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT
                recorded_at, session_key, strategy_name, optimization_mode, optimization_objective,
                root, timeframe, request_start_at, request_end_at,
                generation, generation_budget, survivor_budget, total_evaluations,
                best_validation_score, median_validation_score, best_validation_objective,
                incumbent_validation_score, incumbent_strategy_signature, incumbent_config_json,
                incumbent_validation_realized_pnl, incumbent_validation_closed_trades,
                incumbent_validation_run_name, incumbent_test_realized_pnl,
                incumbent_test_closed_trades, incumbent_test_generated_signals,
                incumbent_test_blocked_signals, incumbent_test_profit_factor,
                incumbent_test_expectancy, incumbent_test_average_trade_net_pnl,
                incumbent_test_run_name, incumbent_test_trade_preview_json,
                incumbent_test_recent_signals_json
            FROM optimizer_generation_history
            WHERE session_key = ?1
            ORDER BY generation DESC
            LIMIT ?2
            "#,
        )?;

        statement
            .query_map(params![session_key, limit as i64], |row| {
                Ok(StoredOptimizerGenerationRecord {
                    recorded_at: row.get(0)?,
                    session_key: row.get(1)?,
                    strategy_name: row.get(2)?,
                    optimization_mode: row.get(3)?,
                    optimization_objective: row.get(4)?,
                    root: row.get(5)?,
                    timeframe: row.get(6)?,
                    request_start_at: row.get(7)?,
                    request_end_at: row.get(8)?,
                    generation: row.get::<_, i64>(9)? as usize,
                    generation_budget: row.get::<_, i64>(10)? as usize,
                    survivor_budget: row.get::<_, i64>(11)? as usize,
                    total_evaluations: row.get::<_, i64>(12)? as usize,
                    best_validation_score: row.get(13)?,
                    median_validation_score: row.get(14)?,
                    best_validation_objective: row.get(15)?,
                    incumbent_validation_score: row.get(16)?,
                    incumbent_strategy_signature: row.get(17)?,
                    incumbent_config_json: row.get(18)?,
                    incumbent_validation_realized_pnl: row.get(19)?,
                    incumbent_validation_closed_trades: row.get::<_, i64>(20)? as usize,
                    incumbent_validation_run_name: row.get(21)?,
                    incumbent_test_realized_pnl: row.get(22)?,
                    incumbent_test_closed_trades: row.get::<_, i64>(23)? as usize,
                    incumbent_test_generated_signals: row.get::<_, i64>(24)? as usize,
                    incumbent_test_blocked_signals: row.get::<_, i64>(25)? as usize,
                    incumbent_test_profit_factor: row.get(26)?,
                    incumbent_test_expectancy: row.get(27)?,
                    incumbent_test_average_trade_net_pnl: row.get(28)?,
                    incumbent_test_run_name: row.get(29)?,
                    incumbent_test_trade_preview_json: row.get(30)?,
                    incumbent_test_recent_signals_json: row.get(31)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn create_paper_trading_session(
        &self,
        record: &PaperTradingSessionRecord,
    ) -> Result<StoredPaperTradingSession> {
        let created_at = Utc::now().to_rfc3339();
        let updated_at = created_at.clone();
        let started_at = if record.status == PaperTradingSessionStatus::Running {
            Some(created_at.clone())
        } else {
            None
        };
        let stopped_at = if record.status == PaperTradingSessionStatus::Stopped {
            Some(created_at.clone())
        } else {
            None
        };

        self.connection.execute(
            r#"
            INSERT INTO paper_trading_sessions (
                created_at, updated_at, status, provider, environment, market_data_source,
                strategy_name, strategy_signature, strategy_config_json, simulation_settings_json,
                optimization_mode, optimization_objective, root, timeframe,
                selected_recorded_at, selected_test_start_at, selected_test_end_at,
                started_at, stopped_at, latest_error
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
            "#,
            params![
                created_at,
                updated_at,
                record.status.as_str(),
                record.provider.as_str(),
                record.environment.as_str(),
                record.market_data_source,
                record.strategy_name,
                record.strategy_signature,
                record.strategy_config_json,
                record.simulation_settings_json,
                record.optimization_mode,
                record.optimization_objective,
                record.root,
                record.timeframe,
                record.selected_recorded_at,
                record.selected_test_start_at,
                record.selected_test_end_at,
                started_at,
                stopped_at,
                Option::<String>::None,
            ],
        )?;
        let session_id = self.connection.last_insert_rowid();

        self.load_paper_trading_session(session_id)?
            .ok_or_else(|| anyhow::anyhow!("paper trading session {session_id} was not persisted"))
    }

    pub fn load_recent_paper_trading_sessions(
        &self,
        limit: usize,
    ) -> Result<Vec<StoredPaperTradingSession>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT
                id, created_at, updated_at, status, provider, environment, market_data_source,
                strategy_name, strategy_signature, strategy_config_json, simulation_settings_json,
                optimization_mode, optimization_objective, root, timeframe,
                selected_recorded_at, selected_test_start_at, selected_test_end_at,
                started_at, stopped_at, latest_error
            FROM paper_trading_sessions
            ORDER BY id DESC
            LIMIT ?1
            "#,
        )?;

        statement
            .query_map(params![limit as i64], |row| {
                let status = parse_paper_trading_session_status(&row.get::<_, String>(3)?)?;
                let provider = parse_paper_trading_provider(&row.get::<_, String>(4)?)?;
                let environment = parse_trading_environment(&row.get::<_, String>(5)?)?;

                Ok(StoredPaperTradingSession {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    updated_at: row.get(2)?,
                    status,
                    provider,
                    environment,
                    market_data_source: row.get(6)?,
                    strategy_name: row.get(7)?,
                    strategy_signature: row.get(8)?,
                    strategy_config_json: row.get(9)?,
                    simulation_settings_json: row.get(10)?,
                    optimization_mode: row.get(11)?,
                    optimization_objective: row.get(12)?,
                    root: row.get(13)?,
                    timeframe: row.get(14)?,
                    selected_recorded_at: row.get(15)?,
                    selected_test_start_at: row.get(16)?,
                    selected_test_end_at: row.get(17)?,
                    started_at: row.get(18)?,
                    stopped_at: row.get(19)?,
                    latest_error: row.get(20)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn load_paper_trading_session(
        &self,
        session_id: i64,
    ) -> Result<Option<StoredPaperTradingSession>> {
        self.connection
            .query_row(
                r#"
                SELECT
                    id, created_at, updated_at, status, provider, environment, market_data_source,
                    strategy_name, strategy_signature, strategy_config_json, simulation_settings_json,
                    optimization_mode, optimization_objective, root, timeframe,
                    selected_recorded_at, selected_test_start_at, selected_test_end_at,
                    started_at, stopped_at, latest_error
                FROM paper_trading_sessions
                WHERE id = ?1
                "#,
                params![session_id],
                |row| {
                    let status = parse_paper_trading_session_status(&row.get::<_, String>(3)?)?;
                    let provider = parse_paper_trading_provider(&row.get::<_, String>(4)?)?;
                    let environment = parse_trading_environment(&row.get::<_, String>(5)?)?;

                    Ok(StoredPaperTradingSession {
                        id: row.get(0)?,
                        created_at: row.get(1)?,
                        updated_at: row.get(2)?,
                        status,
                        provider,
                        environment,
                        market_data_source: row.get(6)?,
                        strategy_name: row.get(7)?,
                        strategy_signature: row.get(8)?,
                        strategy_config_json: row.get(9)?,
                        simulation_settings_json: row.get(10)?,
                        optimization_mode: row.get(11)?,
                        optimization_objective: row.get(12)?,
                        root: row.get(13)?,
                        timeframe: row.get(14)?,
                        selected_recorded_at: row.get(15)?,
                        selected_test_start_at: row.get(16)?,
                        selected_test_end_at: row.get(17)?,
                        started_at: row.get(18)?,
                        stopped_at: row.get(19)?,
                        latest_error: row.get(20)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn update_paper_trading_session_status(
        &self,
        session_id: i64,
        status: PaperTradingSessionStatus,
        latest_error: Option<&str>,
    ) -> Result<Option<StoredPaperTradingSession>> {
        let updated_at = Utc::now().to_rfc3339();
        let started_at = if status == PaperTradingSessionStatus::Running {
            Some(updated_at.clone())
        } else {
            None
        };
        let stopped_at = if matches!(
            status,
            PaperTradingSessionStatus::Stopped | PaperTradingSessionStatus::Failed
        ) {
            Some(updated_at.clone())
        } else {
            None
        };

        self.connection.execute(
            r#"
            UPDATE paper_trading_sessions
            SET
                updated_at = ?2,
                status = ?3,
                started_at = COALESCE(started_at, ?4),
                stopped_at = CASE
                    WHEN ?5 IS NOT NULL THEN ?5
                    ELSE stopped_at
                END,
                latest_error = ?6
            WHERE id = ?1
            "#,
            params![session_id, updated_at, status.as_str(), started_at, stopped_at, latest_error,],
        )?;

        self.load_paper_trading_session(session_id)
    }

    pub fn record_paper_trading_session_event(
        &self,
        session_id: i64,
        level: PaperTradingEventLevel,
        message: &str,
    ) -> Result<StoredPaperTradingSessionEvent> {
        let recorded_at = Utc::now().to_rfc3339();
        self.connection.execute(
            r#"
            INSERT INTO paper_trading_session_events (session_id, recorded_at, level, message)
            VALUES (?1, ?2, ?3, ?4)
            "#,
            params![session_id, recorded_at, level.as_str(), message],
        )?;

        Ok(StoredPaperTradingSessionEvent {
            session_id,
            recorded_at,
            level,
            message: message.to_string(),
        })
    }

    pub fn load_paper_trading_session_events(
        &self,
        session_id: i64,
        limit: usize,
    ) -> Result<Vec<StoredPaperTradingSessionEvent>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT session_id, recorded_at, level, message
            FROM paper_trading_session_events
            WHERE session_id = ?1
            ORDER BY id DESC
            LIMIT ?2
            "#,
        )?;

        statement
            .query_map(params![session_id, limit as i64], |row| {
                let level = parse_paper_trading_event_level(&row.get::<_, String>(2)?)?;

                Ok(StoredPaperTradingSessionEvent {
                    session_id: row.get(0)?,
                    recorded_at: row.get(1)?,
                    level,
                    message: row.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn record_notification(
        &self,
        message: &NotificationMessage,
        receipt: Option<&NotificationReceipt>,
        status: &str,
    ) -> Result<()> {
        self.connection.execute(
            r#"
            INSERT INTO notifications (
                recorded_at, channel, subject, body, status, provider_message_id, signal_card_payload
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
            params![
                Utc::now().to_rfc3339(),
                format!("{:?}", message.channel),
                message.subject,
                message.body,
                status,
                receipt.and_then(|receipt| receipt.provider_message_id.clone()),
                message
                    .signal_card
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
            ],
        )?;

        Ok(())
    }

    pub fn load_operator_snapshot(&self) -> Result<OperatorSnapshot> {
        let last_run = self
            .connection
            .query_row(
                r#"
                SELECT
                    name, created_at, run_kind, run_group, run_rank, strategy_name, root, timeframe,
                    start_at, end_at, processed_bars, realized_pnl, gross_realized_pnl, unrealized_pnl,
                    commissions_paid, max_drawdown, generated_signals, closed_trades
                FROM backtest_runs
                ORDER BY id DESC
                LIMIT 1
                "#,
                [],
                |row| {
                    Ok(StoredRunSummary {
                        name: row.get(0)?,
                        created_at: row.get(1)?,
                        run_kind: row.get(2)?,
                        run_group: row.get(3)?,
                        run_rank: row.get::<_, Option<i64>>(4)?.map(|value| value as usize),
                        strategy_name: row.get(5)?,
                        root: row.get(6)?,
                        timeframe: row.get(7)?,
                        start_at: row.get(8)?,
                        end_at: row.get(9)?,
                        processed_bars: row.get::<_, i64>(10)? as usize,
                        realized_pnl: row.get(11)?,
                        gross_realized_pnl: row.get(12)?,
                        unrealized_pnl: row.get(13)?,
                        commissions_paid: row.get(14)?,
                        max_drawdown: row.get(15)?,
                        generated_signals: row.get::<_, i64>(16)? as usize,
                        closed_trades: row.get::<_, i64>(17)? as usize,
                    })
                },
            )
            .ok();
        let recent_runs = self.load_recent_runs(10)?;
        let strategy_leaderboard = self.load_top_optimized_strategy_results(3)?;
        let paper_trading_sessions = self.load_recent_paper_trading_sessions(10)?;

        let signal_cards = {
            let mut statement = self.connection.prepare(
                r#"
                SELECT recorded_at, channel, status, signal_card_payload
                FROM notifications
                WHERE signal_card_payload IS NOT NULL
                ORDER BY id DESC
                LIMIT 5
                "#,
            )?;
            statement
                .query_map([], |row| {
                    let recorded_at: String = row.get(0)?;
                    let channel: String = row.get(1)?;
                    let status: String = row.get(2)?;
                    let payload: String = row.get(3)?;
                    let card =
                        serde_json::from_str::<SignalCardPayload>(&payload).map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                3,
                                rusqlite::types::Type::Text,
                                Box::new(error),
                            )
                        })?;
                    Ok(StoredSignalCard { recorded_at, channel, status, card })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?
        };

        let stored_market_events =
            self.connection
                .query_row("SELECT COUNT(*) FROM market_events", [], |row| row.get::<_, i64>(0))?
                as usize;

        Ok(OperatorSnapshot {
            last_run,
            recent_runs,
            strategy_leaderboard,
            paper_trading_sessions,
            signal_cards,
            stored_market_events,
        })
    }

    pub fn save_optimizer_state_json(&self, payload_json: &str) -> Result<()> {
        self.connection.execute(
            r#"
            INSERT INTO optimizer_state (id, updated_at, payload_json)
            VALUES (1, ?1, ?2)
            ON CONFLICT(id) DO UPDATE SET
                updated_at = excluded.updated_at,
                payload_json = excluded.payload_json
            "#,
            params![Utc::now().to_rfc3339(), payload_json],
        )?;
        Ok(())
    }

    pub fn load_optimizer_state_json(&self) -> Result<Option<String>> {
        self.connection
            .query_row("SELECT payload_json FROM optimizer_state WHERE id = 1", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()
            .map_err(Into::into)
    }

    fn init(&self) -> Result<()> {
        self.connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS backtest_runs (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL,
                processed_bars INTEGER NOT NULL,
                generated_signals INTEGER NOT NULL,
                blocked_signals INTEGER NOT NULL,
                executed_orders INTEGER NOT NULL,
                closed_trades INTEGER NOT NULL,
                gross_realized_pnl REAL NOT NULL DEFAULT 0.0,
                realized_pnl REAL NOT NULL,
                unrealized_pnl REAL NOT NULL,
                commissions_paid REAL NOT NULL DEFAULT 0.0,
                max_drawdown REAL NOT NULL,
                open_position TEXT,
                strategy_name TEXT NOT NULL DEFAULT '',
                root TEXT NOT NULL DEFAULT '',
                timeframe TEXT NOT NULL DEFAULT '1m',
                start_at TEXT NOT NULL DEFAULT '',
                end_at TEXT NOT NULL DEFAULT '',
                simulation_settings_json TEXT NOT NULL DEFAULT '{}',
                strategy_settings_json TEXT NOT NULL DEFAULT '{}',
                run_kind TEXT NOT NULL DEFAULT 'backtest',
                run_group TEXT,
                run_rank INTEGER
            );

            CREATE TABLE IF NOT EXISTS recommendations (
                id INTEGER PRIMARY KEY,
                run_id INTEGER NOT NULL,
                generated_at TEXT NOT NULL,
                contract TEXT NOT NULL,
                side TEXT NOT NULL,
                allowed INTEGER NOT NULL,
                notes TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS notifications (
                id INTEGER PRIMARY KEY,
                recorded_at TEXT NOT NULL,
                channel TEXT NOT NULL,
                subject TEXT NOT NULL,
                body TEXT NOT NULL,
                status TEXT NOT NULL,
                provider_message_id TEXT,
                signal_card_payload TEXT
            );

            CREATE TABLE IF NOT EXISTS market_events (
                id INTEGER PRIMARY KEY,
                source TEXT NOT NULL,
                vendor_symbol TEXT NOT NULL DEFAULT '',
                timeframe TEXT NOT NULL DEFAULT '1m',
                recorded_at TEXT NOT NULL,
                symbol TEXT NOT NULL,
                raw_payload TEXT NOT NULL,
                normalized_timestamp TEXT NOT NULL,
                normalized_open REAL NOT NULL DEFAULT 0.0,
                normalized_high REAL NOT NULL DEFAULT 0.0,
                normalized_low REAL NOT NULL DEFAULT 0.0,
                normalized_close REAL NOT NULL,
                normalized_volume INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS executed_trades (
                id INTEGER PRIMARY KEY,
                run_id INTEGER NOT NULL,
                entry_time TEXT NOT NULL,
                exit_time TEXT NOT NULL,
                contract TEXT NOT NULL,
                side TEXT NOT NULL,
                quantity INTEGER NOT NULL,
                entry_price REAL NOT NULL,
                exit_price REAL NOT NULL,
                gross_realized_pnl REAL NOT NULL,
                commissions_paid REAL NOT NULL,
                realized_pnl REAL NOT NULL,
                exit_reason TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS optimizer_state (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                updated_at TEXT NOT NULL,
                payload_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS optimized_strategy_results (
                id INTEGER PRIMARY KEY,
                recorded_at TEXT NOT NULL,
                strategy_name TEXT NOT NULL,
                strategy_signature TEXT NOT NULL,
                strategy_config_json TEXT NOT NULL,
                simulation_settings_json TEXT NOT NULL,
                optimization_mode TEXT NOT NULL,
                optimization_objective TEXT NOT NULL,
                root TEXT NOT NULL,
                timeframe TEXT NOT NULL,
                test_start_at TEXT NOT NULL,
                test_end_at TEXT NOT NULL,
                validation_score REAL NOT NULL,
                validation_objective_value REAL NOT NULL DEFAULT 0.0,
                test_objective_value REAL NOT NULL DEFAULT 0.0,
                test_realized_pnl REAL NOT NULL,
                test_gross_realized_pnl REAL NOT NULL DEFAULT 0.0,
                test_commissions_paid REAL NOT NULL DEFAULT 0.0,
                test_max_drawdown REAL NOT NULL DEFAULT 0.0,
                test_closed_trades INTEGER NOT NULL DEFAULT 0,
                test_generated_signals INTEGER NOT NULL DEFAULT 0,
                test_blocked_signals INTEGER NOT NULL DEFAULT 0,
                test_win_rate REAL NOT NULL DEFAULT 0.0,
                test_profit_factor REAL NOT NULL DEFAULT 0.0,
                test_expectancy REAL NOT NULL DEFAULT 0.0,
                test_average_trade_net_pnl REAL NOT NULL DEFAULT 0.0,
                UNIQUE (
                    strategy_signature, simulation_settings_json, root, timeframe, test_start_at, test_end_at
                )
            );

            CREATE TABLE IF NOT EXISTS optimizer_generation_history (
                id INTEGER PRIMARY KEY,
                recorded_at TEXT NOT NULL,
                session_key TEXT NOT NULL,
                strategy_name TEXT NOT NULL,
                optimization_mode TEXT NOT NULL,
                optimization_objective TEXT NOT NULL,
                root TEXT NOT NULL,
                timeframe TEXT NOT NULL,
                request_start_at TEXT NOT NULL,
                request_end_at TEXT NOT NULL,
                generation INTEGER NOT NULL,
                generation_budget INTEGER NOT NULL,
                survivor_budget INTEGER NOT NULL,
                total_evaluations INTEGER NOT NULL,
                best_validation_score REAL NOT NULL,
                median_validation_score REAL NOT NULL,
                best_validation_objective REAL NOT NULL,
                incumbent_validation_score REAL NOT NULL,
                incumbent_strategy_signature TEXT NOT NULL,
                incumbent_config_json TEXT NOT NULL,
                incumbent_validation_realized_pnl REAL NOT NULL DEFAULT 0.0,
                incumbent_validation_closed_trades INTEGER NOT NULL DEFAULT 0,
                incumbent_validation_run_name TEXT NOT NULL DEFAULT '',
                incumbent_test_realized_pnl REAL NOT NULL DEFAULT 0.0,
                incumbent_test_closed_trades INTEGER NOT NULL DEFAULT 0,
                incumbent_test_generated_signals INTEGER NOT NULL DEFAULT 0,
                incumbent_test_blocked_signals INTEGER NOT NULL DEFAULT 0,
                incumbent_test_profit_factor REAL NOT NULL DEFAULT 0.0,
                incumbent_test_expectancy REAL NOT NULL DEFAULT 0.0,
                incumbent_test_average_trade_net_pnl REAL NOT NULL DEFAULT 0.0,
                incumbent_test_run_name TEXT NOT NULL DEFAULT '',
                incumbent_test_trade_preview_json TEXT NOT NULL DEFAULT '[]',
                incumbent_test_recent_signals_json TEXT NOT NULL DEFAULT '[]',
                UNIQUE (session_key, generation)
            );

            CREATE TABLE IF NOT EXISTS paper_trading_sessions (
                id INTEGER PRIMARY KEY,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                status TEXT NOT NULL,
                provider TEXT NOT NULL,
                environment TEXT NOT NULL DEFAULT 'paper',
                market_data_source TEXT NOT NULL,
                strategy_name TEXT NOT NULL,
                strategy_signature TEXT NOT NULL,
                strategy_config_json TEXT NOT NULL,
                simulation_settings_json TEXT NOT NULL,
                optimization_mode TEXT NOT NULL,
                optimization_objective TEXT NOT NULL,
                root TEXT NOT NULL,
                timeframe TEXT NOT NULL,
                selected_recorded_at TEXT NOT NULL,
                selected_test_start_at TEXT NOT NULL,
                selected_test_end_at TEXT NOT NULL,
                started_at TEXT,
                stopped_at TEXT,
                latest_error TEXT
            );

            CREATE TABLE IF NOT EXISTS paper_trading_session_events (
                id INTEGER PRIMARY KEY,
                session_id INTEGER NOT NULL,
                recorded_at TEXT NOT NULL,
                level TEXT NOT NULL,
                message TEXT NOT NULL
            );
            "#,
        )?;
        self.ensure_backtest_run_column("gross_realized_pnl", "REAL NOT NULL DEFAULT 0.0")?;
        self.ensure_backtest_run_column("commissions_paid", "REAL NOT NULL DEFAULT 0.0")?;
        self.ensure_backtest_run_column("strategy_name", "TEXT NOT NULL DEFAULT ''")?;
        self.ensure_backtest_run_column("root", "TEXT NOT NULL DEFAULT ''")?;
        self.ensure_backtest_run_column("timeframe", "TEXT NOT NULL DEFAULT '1m'")?;
        self.ensure_backtest_run_column("start_at", "TEXT NOT NULL DEFAULT ''")?;
        self.ensure_backtest_run_column("end_at", "TEXT NOT NULL DEFAULT ''")?;
        self.ensure_backtest_run_column("simulation_settings_json", "TEXT NOT NULL DEFAULT '{}'")?;
        self.ensure_backtest_run_column("strategy_settings_json", "TEXT NOT NULL DEFAULT '{}'")?;
        self.ensure_backtest_run_column("run_kind", "TEXT NOT NULL DEFAULT 'backtest'")?;
        self.ensure_backtest_run_column("run_group", "TEXT")?;
        self.ensure_backtest_run_column("run_rank", "INTEGER")?;
        self.ensure_market_event_column("vendor_symbol", "TEXT NOT NULL DEFAULT ''")?;
        self.ensure_market_event_column("timeframe", "TEXT NOT NULL DEFAULT '1m'")?;
        self.ensure_market_event_column("normalized_open", "REAL NOT NULL DEFAULT 0.0")?;
        self.ensure_market_event_column("normalized_high", "REAL NOT NULL DEFAULT 0.0")?;
        self.ensure_market_event_column("normalized_low", "REAL NOT NULL DEFAULT 0.0")?;
        self.ensure_market_event_column("normalized_volume", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_notification_column("signal_card_payload", "TEXT")?;
        self.connection.execute(
            r#"
            CREATE UNIQUE INDEX IF NOT EXISTS idx_market_events_dedupe
            ON market_events (source, vendor_symbol, timeframe, normalized_timestamp)
            "#,
            [],
        )?;
        self.ensure_paper_trading_session_column("environment", "TEXT NOT NULL DEFAULT 'paper'")?;

        Ok(())
    }

    fn ensure_backtest_run_column(&self, column_name: &str, sql_fragment: &str) -> Result<()> {
        if self.backtest_run_has_column(column_name)? {
            return Ok(());
        }

        self.connection.execute(
            &format!("ALTER TABLE backtest_runs ADD COLUMN {column_name} {sql_fragment}"),
            [],
        )?;
        Ok(())
    }

    fn ensure_market_event_column(&self, column_name: &str, sql_fragment: &str) -> Result<()> {
        if self.market_event_has_column(column_name)? {
            return Ok(());
        }

        self.connection.execute(
            &format!("ALTER TABLE market_events ADD COLUMN {column_name} {sql_fragment}"),
            [],
        )?;
        Ok(())
    }

    fn market_event_has_column(&self, column_name: &str) -> Result<bool> {
        let mut statement = self.connection.prepare("PRAGMA table_info(market_events)")?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(columns.iter().any(|column| column == column_name))
    }

    fn backtest_run_has_column(&self, column_name: &str) -> Result<bool> {
        let mut statement = self.connection.prepare("PRAGMA table_info(backtest_runs)")?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(columns.iter().any(|column| column == column_name))
    }

    fn ensure_notification_column(&self, column_name: &str, sql_fragment: &str) -> Result<()> {
        if self.notification_has_column(column_name)? {
            return Ok(());
        }

        self.connection.execute(
            &format!("ALTER TABLE notifications ADD COLUMN {column_name} {sql_fragment}"),
            [],
        )?;
        Ok(())
    }

    fn notification_has_column(&self, column_name: &str) -> Result<bool> {
        let mut statement = self.connection.prepare("PRAGMA table_info(notifications)")?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(columns.iter().any(|column| column == column_name))
    }

    fn ensure_paper_trading_session_column(
        &self,
        column_name: &str,
        sql_fragment: &str,
    ) -> Result<()> {
        if self.paper_trading_session_has_column(column_name)? {
            return Ok(());
        }

        self.connection.execute(
            &format!("ALTER TABLE paper_trading_sessions ADD COLUMN {column_name} {sql_fragment}"),
            [],
        )?;
        Ok(())
    }

    fn paper_trading_session_has_column(&self, column_name: &str) -> Result<bool> {
        let mut statement = self.connection.prepare("PRAGMA table_info(paper_trading_sessions)")?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(columns.iter().any(|column| column == column_name))
    }
}

fn to_sql_error(error: chrono::ParseError) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
}

fn parse_paper_trading_provider(value: &str) -> rusqlite::Result<PaperTradingProvider> {
    value.parse().map_err(|error: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        )
    })
}

fn parse_trading_environment(value: &str) -> rusqlite::Result<TradingEnvironment> {
    value.parse().map_err(|error: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        )
    })
}

fn parse_paper_trading_session_status(value: &str) -> rusqlite::Result<PaperTradingSessionStatus> {
    value.parse().map_err(|error: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        )
    })
}

fn parse_paper_trading_event_level(value: &str) -> rusqlite::Result<PaperTradingEventLevel> {
    value.parse().map_err(|error: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BacktestRunMetadata, OptimizedStrategyResultRecord, OptimizerGenerationRecord,
        PaperTradingSessionRecord, SqliteRepository, StoredMarketBar,
    };
    use chrono::{TimeZone, Utc};
    use tradebot_backtest::{
        BacktestMetrics, BacktestReport, ExecutedRecommendation, ExecutedTrade, TradeQualityMetrics,
    };
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, DeliveryChannel, InstrumentId,
        NotificationMessage, NotificationReceipt, PaperTradingEventLevel, PaperTradingProvider,
        PaperTradingSessionStatus, PositionSide, RiskSnapshot, SignalCardPayload, SignalSide,
        SimulationSettings, Timeframe, TradingEnvironment,
    };
    use tradebot_engine::HistoricalDataRequest;

    #[test]
    fn stores_backtest_and_market_events() {
        let repository = SqliteRepository::new(":memory:").unwrap();
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 1.0,
            high: 1.0,
            low: 1.0,
            close: 1.0,
            volume: 1,
        };
        repository
            .upsert_market_bar(&StoredMarketBar {
                source: "databento".into(),
                vendor_symbol: "MES.c.0".into(),
                raw_payload: "raw".into(),
                bar: bar.clone(),
            })
            .unwrap();
        repository
            .record_backtest_run(
                "demo",
                &BacktestReport {
                    metrics: BacktestMetrics {
                        processed_bars: 1,
                        generated_signals: 1,
                        blocked_signals: 0,
                        executed_orders: 1,
                        closed_trades: 0,
                        gross_realized_pnl: 0.0,
                        realized_pnl: 0.0,
                        unrealized_pnl: 0.0,
                        commissions_paid: 0.0,
                        max_drawdown: 0.0,
                        trade_quality: TradeQualityMetrics::default(),
                    },
                    latest_risk: RiskSnapshot::flat(1, 500.0),
                    open_position: Some(tradebot_domain::PaperPosition {
                        contract: ContractId {
                            root: ContractRoot::Mes,
                            month: ContractMonth { year: 2026, month: 3 },
                        },
                        side: PositionSide::Long,
                        quantity: 1,
                        average_price: 1.0,
                        realized_pnl: 0.0,
                        unrealized_pnl: 0.0,
                    }),
                    recommendations: vec![ExecutedRecommendation {
                        generated_at: bar.timestamp,
                        contract: "MESH26".into(),
                        side: SignalSide::Long,
                        allowed: true,
                        notes: vec!["opened".into()],
                    }],
                    trades: vec![ExecutedTrade {
                        entry_time: bar.timestamp,
                        exit_time: bar.timestamp,
                        contract: "MESH26".into(),
                        side: PositionSide::Long,
                        quantity: 1,
                        entry_price: 1.0,
                        exit_price: 1.0,
                        gross_realized_pnl: 0.0,
                        commissions_paid: 0.0,
                        realized_pnl: 0.0,
                        exit_reason: "reverse signal".into(),
                    }],
                },
                &BacktestRunMetadata {
                    strategy_name: "fair_value_gap".into(),
                    request: HistoricalDataRequest {
                        root: ContractRoot::Mes,
                        timeframe: Timeframe::OneMinute,
                        start: bar.timestamp,
                        end: bar.timestamp,
                    },
                    simulation_settings: SimulationSettings::default(),
                    strategy_settings_json: "{\"min_gap_points\":2.0}".into(),
                    run_kind: "backtest".into(),
                    run_group: None,
                    run_rank: None,
                },
            )
            .unwrap();
        repository
            .record_notification(
                &NotificationMessage {
                    channel: DeliveryChannel::Telegram,
                    subject: "signal".into(),
                    body: "body".into(),
                    media: None,
                    signal_card: None,
                },
                Some(&NotificationReceipt {
                    channel: DeliveryChannel::Telegram,
                    provider_message_id: Some("1".into()),
                    delivered_at: bar.timestamp,
                }),
                "delivered",
            )
            .unwrap();

        let snapshot = repository.load_operator_snapshot().unwrap();
        let trades = repository.load_run_trades("demo").unwrap();

        assert_eq!(snapshot.stored_market_events, 1);
        assert!(snapshot.last_run.is_some());
        assert_eq!(snapshot.recent_runs.len(), 1);
        assert!(snapshot.strategy_leaderboard.is_empty());
        assert!(snapshot.paper_trading_sessions.is_empty());
        assert!(snapshot.signal_cards.is_empty());
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].exit_reason, "reverse signal");
    }

    #[test]
    fn stores_signal_card_feed_items() {
        let repository = SqliteRepository::new(":memory:").unwrap();
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 5000.0,
            high: 5002.0,
            low: 4999.0,
            close: 5001.0,
            volume: 42,
        };

        repository
            .record_notification(
                &NotificationMessage {
                    channel: DeliveryChannel::Telegram,
                    subject: "MESH26 1m Bullish Setup".into(),
                    body: "summary".into(),
                    media: None,
                    signal_card: Some(SignalCardPayload {
                        title: "MESH26 1m Bullish Setup".into(),
                        eyebrow: "Micro E-mini S&P 500 | Moving Average Crossover".into(),
                        summary: "Summary".into(),
                        metric_line: "Entry 5001.00 | Stop 4995.00 | Target 5012.00".into(),
                        footer: "2026-03-09 14:00 UTC | Manual ack required | Volume 42".into(),
                        side: SignalSide::Long,
                        entry_reference: 5001.0,
                        stop_loss: Some(4995.0),
                        take_profit: Some(5012.0),
                        context_bars: vec![bar.clone()],
                    }),
                },
                Some(&NotificationReceipt {
                    channel: DeliveryChannel::Telegram,
                    provider_message_id: Some("1".into()),
                    delivered_at: bar.timestamp,
                }),
                "delivered",
            )
            .unwrap();

        let snapshot = repository.load_operator_snapshot().unwrap();

        assert_eq!(snapshot.signal_cards.len(), 1);
        assert!(snapshot.strategy_leaderboard.is_empty());
        assert!(snapshot.paper_trading_sessions.is_empty());
        assert_eq!(snapshot.signal_cards[0].card.title, "MESH26 1m Bullish Setup");
        assert_eq!(snapshot.signal_cards[0].card.context_bars, vec![bar]);
    }

    #[test]
    fn upserts_and_loads_normalized_market_bars() {
        let repository = SqliteRepository::new(":memory:").unwrap();
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mnq),
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 100.0,
            high: 101.0,
            low: 99.0,
            close: 100.5,
            volume: 10,
        };

        let stored = StoredMarketBar {
            source: "databento_historical".into(),
            vendor_symbol: "MNQ.c.0".into(),
            raw_payload: "{\"close\":100.5}".into(),
            bar: bar.clone(),
        };

        repository.upsert_market_bar(&stored).unwrap();
        repository.upsert_market_bar(&stored).unwrap();

        let loaded = repository
            .load_market_bars(
                "databento_historical",
                ContractRoot::Mnq,
                Timeframe::OneMinute,
                Utc.with_ymd_and_hms(2026, 3, 9, 13, 59, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
            )
            .unwrap();
        let range = repository
            .market_data_range("databento_historical", ContractRoot::Mnq, Timeframe::OneMinute)
            .unwrap();

        assert_eq!(loaded, vec![bar]);
        assert_eq!(range.unwrap().start, Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap());
        assert_eq!(repository.load_operator_snapshot().unwrap().stored_market_events, 1);
    }

    #[test]
    fn stores_and_loads_optimizer_state_json() {
        let repository = SqliteRepository::new(":memory:").unwrap();

        assert!(repository.load_optimizer_state_json().unwrap().is_none());

        repository
            .save_optimizer_state_json("{\"generation\":3,\"incumbent\":\"fair_value_gap\"}")
            .unwrap();

        assert_eq!(
            repository.load_optimizer_state_json().unwrap(),
            Some("{\"generation\":3,\"incumbent\":\"fair_value_gap\"}".to_string())
        );
    }

    #[test]
    fn stores_and_ranks_optimized_strategy_results() {
        let repository = SqliteRepository::new(":memory:").unwrap();

        for (suffix, pnl) in
            [("first", 125.0), ("second", 310.0), ("third", 220.0), ("fourth", 90.0)]
        {
            repository
                .upsert_optimized_strategy_result(&OptimizedStrategyResultRecord {
                    strategy_name: "moving_average_crossover".to_string(),
                    strategy_signature: format!("signature-{suffix}"),
                    strategy_config_json: format!("{{\"variant\":\"{suffix}\"}}"),
                    simulation_settings_json: "{}".to_string(),
                    optimization_mode: "Execution-aware".to_string(),
                    optimization_objective: "Highest validation net PnL".to_string(),
                    root: "MNQ".to_string(),
                    timeframe: "1m".to_string(),
                    test_start_at: "2026-01-01T14:00:00Z".to_string(),
                    test_end_at: "2026-01-01T15:00:00Z".to_string(),
                    validation_score: pnl / 10.0,
                    validation_objective_value: pnl / 10.0,
                    test_objective_value: pnl / 10.0,
                    test_realized_pnl: pnl,
                    test_gross_realized_pnl: pnl + 10.0,
                    test_commissions_paid: 3.0,
                    test_max_drawdown: 20.0,
                    test_closed_trades: 4,
                    test_generated_signals: 6,
                    test_blocked_signals: 1,
                    test_win_rate: 55.0,
                    test_profit_factor: 1.4,
                    test_expectancy: 12.0,
                    test_average_trade_net_pnl: 8.0,
                })
                .unwrap();
        }

        let top = repository.load_top_optimized_strategy_results(3).unwrap();
        let snapshot = repository.load_operator_snapshot().unwrap();

        assert_eq!(top.len(), 3);
        assert_eq!(top[0].test_realized_pnl, 310.0);
        assert_eq!(top[1].test_realized_pnl, 220.0);
        assert_eq!(top[2].test_realized_pnl, 125.0);
        assert_eq!(snapshot.strategy_leaderboard.len(), 3);
        assert_eq!(snapshot.strategy_leaderboard[0].test_realized_pnl, 310.0);
        assert!(snapshot.paper_trading_sessions.is_empty());
    }

    #[test]
    fn stores_optimizer_generation_history_by_session() {
        let repository = SqliteRepository::new(":memory:").unwrap();

        repository
            .record_optimizer_generation(&OptimizerGenerationRecord {
                session_key: "session-a".to_string(),
                strategy_name: "opening_box_rejection".to_string(),
                optimization_mode: "Execution-aware".to_string(),
                optimization_objective: "Highest validation net PnL".to_string(),
                root: "MNQ".to_string(),
                timeframe: "1m".to_string(),
                request_start_at: "2026-01-01T00:00:00Z".to_string(),
                request_end_at: "2026-03-31T00:00:00Z".to_string(),
                generation: 1,
                generation_budget: 1000,
                survivor_budget: 31,
                total_evaluations: 1031,
                best_validation_score: 12.5,
                median_validation_score: 3.5,
                best_validation_objective: 18.0,
                incumbent_validation_score: 12.5,
                incumbent_strategy_signature: "sig-1".to_string(),
                incumbent_config_json: "{\"breakout_buffer_points\":0.5}".to_string(),
                incumbent_validation_realized_pnl: 120.0,
                incumbent_validation_closed_trades: 6,
                incumbent_validation_run_name: "optimizer-validation".to_string(),
                incumbent_test_realized_pnl: 75.0,
                incumbent_test_closed_trades: 5,
                incumbent_test_generated_signals: 7,
                incumbent_test_blocked_signals: 0,
                incumbent_test_profit_factor: 1.6,
                incumbent_test_expectancy: 15.0,
                incumbent_test_average_trade_net_pnl: 15.0,
                incumbent_test_run_name: "optimizer-test".to_string(),
                incumbent_test_trade_preview_json: "[{\"entry_time\":\"2026-03-01 10:00\"}]"
                    .to_string(),
                incumbent_test_recent_signals_json: "[{\"generated_at\":\"2026-03-01 10:00\"}]"
                    .to_string(),
            })
            .unwrap();
        repository
            .record_optimizer_generation(&OptimizerGenerationRecord {
                session_key: "session-a".to_string(),
                strategy_name: "opening_box_rejection".to_string(),
                optimization_mode: "Execution-aware".to_string(),
                optimization_objective: "Highest validation net PnL".to_string(),
                root: "MNQ".to_string(),
                timeframe: "1m".to_string(),
                request_start_at: "2026-01-01T00:00:00Z".to_string(),
                request_end_at: "2026-03-31T00:00:00Z".to_string(),
                generation: 2,
                generation_budget: 1000,
                survivor_budget: 31,
                total_evaluations: 2062,
                best_validation_score: 13.5,
                median_validation_score: 4.0,
                best_validation_objective: 19.0,
                incumbent_validation_score: 13.5,
                incumbent_strategy_signature: "sig-2".to_string(),
                incumbent_config_json: "{\"breakout_buffer_points\":0.75}".to_string(),
                incumbent_validation_realized_pnl: 135.0,
                incumbent_validation_closed_trades: 7,
                incumbent_validation_run_name: "optimizer-validation-2".to_string(),
                incumbent_test_realized_pnl: 90.0,
                incumbent_test_closed_trades: 6,
                incumbent_test_generated_signals: 8,
                incumbent_test_blocked_signals: 1,
                incumbent_test_profit_factor: 1.8,
                incumbent_test_expectancy: 15.0,
                incumbent_test_average_trade_net_pnl: 15.0,
                incumbent_test_run_name: "optimizer-test-2".to_string(),
                incumbent_test_trade_preview_json: "[{\"entry_time\":\"2026-03-02 10:00\"}]"
                    .to_string(),
                incumbent_test_recent_signals_json: "[{\"generated_at\":\"2026-03-02 10:00\"}]"
                    .to_string(),
            })
            .unwrap();
        repository
            .record_optimizer_generation(&OptimizerGenerationRecord {
                session_key: "session-b".to_string(),
                strategy_name: "moving_average_crossover".to_string(),
                optimization_mode: "Strategy-only".to_string(),
                optimization_objective: "Most signals".to_string(),
                root: "MES".to_string(),
                timeframe: "1m".to_string(),
                request_start_at: "2026-01-01T00:00:00Z".to_string(),
                request_end_at: "2026-03-31T00:00:00Z".to_string(),
                generation: 1,
                generation_budget: 1000,
                survivor_budget: 31,
                total_evaluations: 1031,
                best_validation_score: 4.0,
                median_validation_score: 2.0,
                best_validation_objective: 4.0,
                incumbent_validation_score: 4.0,
                incumbent_strategy_signature: "sig-b".to_string(),
                incumbent_config_json: "{\"short_window\":5}".to_string(),
                incumbent_validation_realized_pnl: 0.0,
                incumbent_validation_closed_trades: 0,
                incumbent_validation_run_name: "".to_string(),
                incumbent_test_realized_pnl: 0.0,
                incumbent_test_closed_trades: 0,
                incumbent_test_generated_signals: 4,
                incumbent_test_blocked_signals: 0,
                incumbent_test_profit_factor: 0.0,
                incumbent_test_expectancy: 0.0,
                incumbent_test_average_trade_net_pnl: 0.0,
                incumbent_test_run_name: "".to_string(),
                incumbent_test_trade_preview_json: "[]".to_string(),
                incumbent_test_recent_signals_json: "[]".to_string(),
            })
            .unwrap();

        let history = repository.load_optimizer_generation_history("session-a", 10).unwrap();

        assert_eq!(history.len(), 2);
        assert_eq!(history[0].generation, 2);
        assert_eq!(history[0].incumbent_strategy_signature, "sig-2");
        assert_eq!(history[1].generation, 1);
    }

    #[test]
    fn creates_and_updates_paper_trading_sessions() {
        let repository = SqliteRepository::new(":memory:").unwrap();

        let created = repository
            .create_paper_trading_session(&PaperTradingSessionRecord {
                status: PaperTradingSessionStatus::PendingConfiguration,
                provider: PaperTradingProvider::Unspecified,
                environment: TradingEnvironment::Paper,
                market_data_source: "databento_historical".to_string(),
                strategy_name: "moving_average_crossover".to_string(),
                strategy_signature: "signature-one".to_string(),
                strategy_config_json: "{\"short_window\":5}".to_string(),
                simulation_settings_json: "{\"order_size\":1}".to_string(),
                optimization_mode: "Execution-aware".to_string(),
                optimization_objective: "Highest validation net PnL".to_string(),
                root: "MNQ".to_string(),
                timeframe: "1m".to_string(),
                selected_recorded_at: "2026-03-29T12:00:00Z".to_string(),
                selected_test_start_at: "2026-01-01T14:00:00Z".to_string(),
                selected_test_end_at: "2026-01-01T15:00:00Z".to_string(),
            })
            .unwrap();

        assert_eq!(created.status, PaperTradingSessionStatus::PendingConfiguration);
        assert_eq!(created.provider, PaperTradingProvider::Unspecified);
        assert_eq!(created.environment, TradingEnvironment::Paper);
        assert_eq!(created.market_data_source, "databento_historical");

        let updated = repository
            .update_paper_trading_session_status(
                created.id,
                PaperTradingSessionStatus::Stopped,
                Some("session stopped by operator"),
            )
            .unwrap()
            .unwrap();

        assert_eq!(updated.status, PaperTradingSessionStatus::Stopped);
        assert_eq!(updated.latest_error.as_deref(), Some("session stopped by operator"));
        assert!(updated.stopped_at.is_some());
    }

    #[test]
    fn stores_paper_trading_session_events_in_reverse_chronological_order() {
        let repository = SqliteRepository::new(":memory:").unwrap();
        let session = repository
            .create_paper_trading_session(&PaperTradingSessionRecord {
                status: PaperTradingSessionStatus::Configured,
                provider: PaperTradingProvider::TopstepX,
                environment: TradingEnvironment::Evaluation,
                market_data_source: "preferred".to_string(),
                strategy_name: "fair_value_gap".to_string(),
                strategy_signature: "signature-two".to_string(),
                strategy_config_json: "{}".to_string(),
                simulation_settings_json: "{}".to_string(),
                optimization_mode: "Strategy-only".to_string(),
                optimization_objective: "Highest validation score".to_string(),
                root: "MES".to_string(),
                timeframe: "1m".to_string(),
                selected_recorded_at: "2026-03-29T13:00:00Z".to_string(),
                selected_test_start_at: "2026-01-02T14:00:00Z".to_string(),
                selected_test_end_at: "2026-01-02T15:00:00Z".to_string(),
            })
            .unwrap();

        repository
            .record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Info,
                "Session created from leaderboard.",
            )
            .unwrap();
        repository
            .record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Warning,
                "Provider adapter has not been configured yet.",
            )
            .unwrap();

        let events = repository.load_paper_trading_session_events(session.id, 10).unwrap();
        let snapshot = repository.load_operator_snapshot().unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].level, PaperTradingEventLevel::Warning);
        assert_eq!(events[1].level, PaperTradingEventLevel::Info);
        assert_eq!(snapshot.paper_trading_sessions.len(), 1);
        assert_eq!(snapshot.paper_trading_sessions[0].id, session.id);
        assert_eq!(snapshot.paper_trading_sessions[0].environment, TradingEnvironment::Evaluation);
    }
}
