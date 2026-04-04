use crate::provider_runtime::ProviderOrderSubmission;
use tradebot_domain::OrderSide;
use tradebot_execution::TradingAccountSnapshot;

pub(super) fn format_order_submission_event(submission: &ProviderOrderSubmission) -> String {
    let mut message = format!(
        "Submitted IBKR paper order {} {} x{} on account {} (conid {} status={})",
        display_order_side(submission.side),
        submission.contract,
        submission.quantity,
        submission.account_id,
        submission.conid,
        submission.order_status.as_deref().unwrap_or("unknown")
    );
    if !submission.warnings.is_empty() {
        message.push_str(" warnings=");
        message.push_str(&submission.warnings.join(" | "));
    }
    message
}

fn display_order_side(side: OrderSide) -> &'static str {
    match side {
        OrderSide::Buy => "BUY",
        OrderSide::Sell => "SELL",
    }
}

pub(super) fn format_account_snapshot_event(snapshot: &TradingAccountSnapshot) -> String {
    format!(
        "Connected to {} {} account {} | net_liq={} cash={} positions={}",
        snapshot.provider,
        snapshot.environment,
        snapshot.account_id.as_deref().unwrap_or("unknown"),
        display_optional_money(snapshot.net_liquidation_value),
        display_optional_money(snapshot.cash_balance),
        snapshot.positions.len()
    )
}

pub(super) fn print_account_snapshot(snapshot: &TradingAccountSnapshot) {
    println!("provider_snapshot:");
    println!("  connected={}", snapshot.connected);
    if let Some(account_id) = &snapshot.account_id {
        println!("  account_id={account_id}");
    }
    if let Some(net_liq) = snapshot.net_liquidation_value {
        println!("  net_liquidation_value={net_liq:.2}");
    }
    if let Some(cash_balance) = snapshot.cash_balance {
        println!("  cash_balance={cash_balance:.2}");
    }
    if let Some(realized_pnl) = snapshot.realized_pnl {
        println!("  realized_pnl={realized_pnl:.2}");
    }
    if let Some(unrealized_pnl) = snapshot.unrealized_pnl {
        println!("  unrealized_pnl={unrealized_pnl:.2}");
    }
    println!("  positions={}", snapshot.positions.len());
}

fn display_optional_money(value: Option<f64>) -> String {
    value.map(|value| format!("{value:.2}")).unwrap_or_else(|| "n/a".to_string())
}
