use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use tradebot_backtest::BacktestReport;
use tradebot_domain::{
    Bar, ContractRoot, InstrumentId, NotificationMessage, NotificationReceipt, SignalCardPayload,
    SimulationSettings, Timeframe,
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
pub struct OperatorSnapshot {
    pub last_run: Option<StoredRunSummary>,
    pub recent_runs: Vec<StoredRunSummary>,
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

        Ok(OperatorSnapshot { last_run, recent_runs, signal_cards, stored_market_events })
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
}

fn to_sql_error(error: chrono::ParseError) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
}

#[cfg(test)]
mod tests {
    use super::{BacktestRunMetadata, SqliteRepository, StoredMarketBar};
    use chrono::{TimeZone, Utc};
    use tradebot_backtest::{
        BacktestMetrics, BacktestReport, ExecutedRecommendation, ExecutedTrade, TradeQualityMetrics,
    };
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, DeliveryChannel, InstrumentId,
        NotificationMessage, NotificationReceipt, PositionSide, RiskSnapshot, SignalCardPayload,
        SignalSide, SimulationSettings, Timeframe,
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
}
