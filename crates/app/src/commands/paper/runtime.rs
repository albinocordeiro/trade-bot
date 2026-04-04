use crate::config::AppConfig;
use crate::paper_runtime::LivePaperRuntime;
use crate::provider_runtime::{
    ProviderOrderSubmission, connect_runtime_broker, submit_manual_order,
};
use anyhow::{Context, Result};
use chrono::Utc;
use std::{thread, time::Duration};
use tradebot_domain::{
    OrderSide, PaperTradingEventLevel, PaperTradingSessionStatus, SimulationSettings,
};
use tradebot_engine::QuarterlyRollPolicy;
use tradebot_storage::SqliteRepository;

use super::display::format_order_submission_event;
use super::session::{
    default_session_order_quantity, ensure_runtime_starts_flat, load_required_paper_session,
    load_session_strategy_manifest, parse_paper_session_root, parse_paper_session_timeframe,
    start_paper_trading_session, stop_paper_trading_session,
};
use crate::commands::research::configured_delivery_channels;

pub(super) fn run_paper_trading_runtime(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
    poll_seconds: u64,
    bootstrap_bars: usize,
    max_polls: Option<usize>,
) -> Result<()> {
    let session = start_paper_trading_session(repository, config, session_id)?;
    let root = parse_paper_session_root(&session)?;
    let timeframe = parse_paper_session_timeframe(&session)?;
    let strategy_manifest = load_session_strategy_manifest(&session)?;
    let simulation_settings =
        serde_json::from_str::<SimulationSettings>(&session.simulation_settings_json)
            .with_context(|| {
                format!("paper session {} has invalid simulation settings JSON", session.id)
            })?;
    let mut broker = connect_runtime_broker(config, &session)?;
    ensure_runtime_starts_flat(root, &broker.as_mut().sync_account_snapshot()?)?;

    let mut runtime = LivePaperRuntime::from_manifest(
        &strategy_manifest,
        root,
        timeframe,
        bootstrap_bars,
        config.strategy.roll_days_before_expiry,
        simulation_settings,
        config.prop_rule_settings(),
        configured_delivery_channels(config),
        config.prop_rule_settings().manual_ack_required,
    )?;
    let bootstrap = runtime.bootstrap(broker.as_mut())?;
    let bootstrap_message = format!(
        "Live paper runtime bootstrapped with {} historical {} bars; frontier={}",
        bootstrap.warmed_bars,
        timeframe.label(),
        bootstrap
            .last_processed_closed_bar
            .map(|timestamp| timestamp.to_rfc3339())
            .unwrap_or_else(|| "n/a".to_string())
    );
    repository.record_paper_trading_session_event(
        session.id,
        PaperTradingEventLevel::Info,
        &bootstrap_message,
    )?;
    println!("{bootstrap_message}");

    let poll_limit = max_polls.unwrap_or(usize::MAX);
    let mut polls_completed = 0usize;
    loop {
        if polls_completed >= poll_limit {
            break;
        }

        let summary = match runtime.poll_once(broker.as_mut()) {
            Ok(summary) => summary,
            Err(error) => {
                let message = format!("Live paper runtime failed: {error}");
                repository.update_paper_trading_session_status(
                    session.id,
                    PaperTradingSessionStatus::Failed,
                    Some(&message),
                )?;
                repository.record_paper_trading_session_event(
                    session.id,
                    PaperTradingEventLevel::Error,
                    &message,
                )?;
                return Err(error);
            }
        };

        if summary.processed_bars > 0 || !summary.notes.is_empty() {
            let poll_message = format!(
                "Processed {} closed {} bars; routed_orders={}; notes={}",
                summary.processed_bars,
                timeframe.label(),
                summary.routed_orders,
                if summary.notes.is_empty() {
                    "none".to_string()
                } else {
                    summary.notes.join(" | ")
                }
            );
            repository.record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Info,
                &poll_message,
            )?;
            println!("{poll_message}");
        }

        polls_completed += 1;
        if polls_completed >= poll_limit {
            break;
        }
        thread::sleep(Duration::from_secs(poll_seconds.max(1)));
    }

    let stopped = stop_paper_trading_session(repository, session.id)?;
    println!(
        "paper session {} updated: status={} stopped_at={}",
        stopped.id,
        stopped.status,
        stopped.stopped_at.unwrap_or_else(|| "n/a".to_string())
    );
    Ok(())
}

pub(super) fn place_paper_trading_order(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
    side: OrderSide,
    quantity_override: Option<i32>,
) -> Result<ProviderOrderSubmission> {
    let session = load_required_paper_session(repository, session_id)?;
    let root = parse_paper_session_root(&session)?;
    let quantity = quantity_override.unwrap_or(default_session_order_quantity(&session)?).max(1);
    let contract = QuarterlyRollPolicy::new(config.strategy.roll_days_before_expiry)
        .front_month_for(root, Utc::now());
    match submit_manual_order(config, &session, contract, side, quantity) {
        Ok(submission) => {
            repository.update_paper_trading_session_status(
                session.id,
                PaperTradingSessionStatus::Running,
                None,
            )?;
            repository.record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Info,
                &format_order_submission_event(&submission),
            )?;
            Ok(submission)
        }
        Err(error) => {
            repository.record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Error,
                &format!("Order routing failed: {error}"),
            )?;
            Err(error)
        }
    }
}
