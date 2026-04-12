use crate::{
    cli::IbkrCommand,
    config::{AppConfig, IbkrConfig},
    provider_runtime::probe_ibkr_gateway_readiness,
};
use anyhow::{Context, Result, anyhow, bail};
use std::{
    process::{Child, Command as ProcessCommand, Stdio},
    thread,
    time::{Duration, Instant},
};
use tradebot_domain::TradingEnvironment;
use tradebot_execution::IbkrGatewayReadiness;

#[derive(Clone, Debug)]
pub(crate) struct IbkrStatusSnapshot {
    pub environment: TradingEnvironment,
    pub login_url: String,
    pub readiness: IbkrGatewayReadiness,
}

const LOGIN_GUIDANCE_LINES: [&str; 4] = [
    "- Sign in manually on the same machine as trade-bot.",
    "- IBKR requires reauthentication after midnight for individual-client sessions.",
    "- Only one brokerage session per username can be active across IBKR services.",
    "- trade-bot does not automate IBKR authentication.",
];

pub(super) fn run_ibkr_command(command: IbkrCommand, config: &AppConfig) -> Result<()> {
    match command {
        IbkrCommand::Status { environment } => {
            print_gateway_status(config, resolved_environment(config, environment))
        }
        IbkrCommand::Start { environment, open } => {
            start_gateway(config, resolved_environment(config, environment), open)
        }
        IbkrCommand::Login { open } => print_login_guidance(config, open),
    }
}

fn resolved_environment(
    config: &AppConfig,
    environment: Option<crate::cli::CliTradingEnvironment>,
) -> TradingEnvironment {
    environment
        .map(TradingEnvironment::from)
        .unwrap_or_else(|| config.default_paper_trading_environment())
}

fn print_gateway_status(config: &AppConfig, environment: TradingEnvironment) -> Result<()> {
    let snapshot = ibkr_status_snapshot(config, environment)?;
    print_status_lines(config, &snapshot)
}

fn start_gateway(
    config: &AppConfig,
    environment: TradingEnvironment,
    open_browser: bool,
) -> Result<()> {
    let (snapshot, launch_note) = start_gateway_for_environment(config, environment, open_browser)?;
    if let Some(launch_note) = launch_note {
        println!("{launch_note}");
    }
    print_status_lines(config, &snapshot)?;
    Ok(())
}

pub(crate) fn start_gateway_for_environment(
    config: &AppConfig,
    environment: TradingEnvironment,
    open_browser: bool,
) -> Result<(IbkrStatusSnapshot, Option<String>)> {
    let ibkr = config.ibkr_config();
    let initial_snapshot = ibkr_status_snapshot(config, environment)?;
    if !matches!(initial_snapshot.readiness, IbkrGatewayReadiness::Unreachable { .. }) {
        if ibkr.should_open_login_browser(open_browser) {
            maybe_open_login_browser(&initial_snapshot.login_url)?;
        }
        return Ok((
            initial_snapshot,
            Some("IBKR gateway is already reachable; skipping launcher.".to_string()),
        ));
    }

    let launched_process = spawn_gateway_process(ibkr)?;
    let pid = launched_process.id();
    let snapshot =
        wait_for_gateway_readiness(config, environment, ibkr.gateway_start_timeout_seconds())?;
    if matches!(snapshot.readiness, IbkrGatewayReadiness::Unreachable { .. }) {
        bail!(
            "configured IBKR gateway command ran, but the gateway remained unreachable after {} seconds",
            ibkr.gateway_start_timeout_seconds()
        );
    }
    if ibkr.should_open_login_browser(open_browser) {
        maybe_open_login_browser(&snapshot.login_url)?;
    }

    Ok((snapshot, Some(format!("Launched configured IBKR gateway command (pid {pid})."))))
}

fn wait_for_gateway_readiness(
    config: &AppConfig,
    environment: TradingEnvironment,
    timeout_seconds: u64,
) -> Result<IbkrStatusSnapshot> {
    let start = Instant::now();
    let timeout = Duration::from_secs(timeout_seconds.max(1));
    let mut last_snapshot = ibkr_status_snapshot(config, environment)?;

    while start.elapsed() < timeout {
        if !matches!(last_snapshot.readiness, IbkrGatewayReadiness::Unreachable { .. }) {
            return Ok(last_snapshot);
        }
        thread::sleep(Duration::from_millis(500));
        last_snapshot = ibkr_status_snapshot(config, environment)?;
    }

    Ok(last_snapshot)
}

fn spawn_gateway_process(ibkr: &IbkrConfig) -> Result<Child> {
    let command = ibkr
        .gateway_command
        .as_deref()
        .map(str::trim)
        .filter(|command| !command.is_empty())
        .ok_or_else(|| {
            anyhow!(
                "[ibkr].gateway_command is not configured; set it before using `tradebot ibkr start`"
            )
        })?;

    let mut process = ProcessCommand::new(command);
    process
        .args(&ibkr.gateway_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if let Some(working_directory) = ibkr.gateway_working_directory.as_deref() {
        process.current_dir(working_directory);
    }

    process
        .spawn()
        .with_context(|| format!("failed to launch configured IBKR gateway command '{command}'"))
}

fn print_login_guidance(config: &AppConfig, open_browser: bool) -> Result<()> {
    let login_url = login_guidance_with_optional_open(config, open_browser)?;

    println!("Open the IBKR Client Portal Gateway on this machine:");
    println!("  {login_url}");
    println!();
    println!("Notes:");
    for line in LOGIN_GUIDANCE_LINES {
        println!("{line}");
    }

    Ok(())
}

pub(crate) fn login_guidance_with_optional_open(
    config: &AppConfig,
    open_browser: bool,
) -> Result<String> {
    let login_url = config.ibkr_config().login_url()?;

    if config.ibkr_config().should_open_login_browser(open_browser) {
        maybe_open_login_browser(&login_url)?;
    }

    Ok(login_url)
}

pub(crate) fn ibkr_status_snapshot(
    config: &AppConfig,
    environment: TradingEnvironment,
) -> Result<IbkrStatusSnapshot> {
    let login_url = config.ibkr_config().login_url()?;
    let readiness = probe_ibkr_gateway_readiness(config, environment)?;
    Ok(IbkrStatusSnapshot { environment, login_url, readiness })
}

fn print_status_lines(config: &AppConfig, snapshot: &IbkrStatusSnapshot) -> Result<()> {
    println!("ibkr_gateway_base_url={}", config.ibkr_config().gateway_base_url);
    println!("ibkr_login_url={}", snapshot.login_url);
    println!("expected_environment={}", snapshot.environment.as_str());
    println!("readiness={}", snapshot.readiness.label());
    println!("detail={}", readiness_detail(&snapshot.readiness));
    println!("next_step={}", readiness_next_step(&snapshot.readiness, &snapshot.login_url));
    Ok(())
}

fn maybe_open_login_browser(login_url: &str) -> Result<()> {
    match open_login_browser(login_url) {
        Ok(()) => {
            println!("browser_open=ok");
            Ok(())
        }
        Err(error) => {
            eprintln!("browser_open=failed detail={error}; open this URL manually: {login_url}");
            Ok(())
        }
    }
}

fn open_login_browser(login_url: &str) -> Result<()> {
    let mut process = browser_open_command(login_url);
    process
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to open the default browser for {login_url}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn browser_open_command(login_url: &str) -> ProcessCommand {
    let mut command = ProcessCommand::new("open");
    command.arg(login_url);
    command
}

#[cfg(target_os = "linux")]
fn browser_open_command(login_url: &str) -> ProcessCommand {
    let mut command = ProcessCommand::new("xdg-open");
    command.arg(login_url);
    command
}

#[cfg(target_os = "windows")]
fn browser_open_command(login_url: &str) -> ProcessCommand {
    let mut command = ProcessCommand::new("cmd");
    command.args(["/C", "start", "", login_url]);
    command
}

pub(crate) fn readiness_detail(readiness: &IbkrGatewayReadiness) -> String {
    match readiness {
        IbkrGatewayReadiness::Unreachable { details } => details.clone(),
        IbkrGatewayReadiness::LoginRequired { authenticated, connected, message } => {
            let suffix = message
                .as_deref()
                .map(|message| format!("; message={message}"))
                .unwrap_or_default();
            format!(
                "gateway reachable but session is not ready (authenticated={authenticated} connected={connected}{suffix})"
            )
        }
        IbkrGatewayReadiness::BrokerageSessionInitRequired { details } => details.clone(),
        IbkrGatewayReadiness::AuthenticatedUnknownContext { details } => details.clone(),
        IbkrGatewayReadiness::WrongEnvironment { expected, actual } => format!(
            "gateway is authenticated to the '{}' environment but trade-bot expected '{}'",
            actual.as_str(),
            expected.as_str()
        ),
        IbkrGatewayReadiness::AccountMismatch { configured_account, observed_accounts } => format!(
            "configured account '{}' does not match gateway account context {:?}",
            configured_account, observed_accounts
        ),
        IbkrGatewayReadiness::Ready { account_id } => {
            format!("gateway is authenticated and ready for account '{account_id}'")
        }
    }
}

pub(crate) fn readiness_next_step(readiness: &IbkrGatewayReadiness, login_url: &str) -> String {
    match readiness {
        IbkrGatewayReadiness::Unreachable { .. } => {
            format!("Start the local IBKR Client Portal Gateway, then open {login_url}")
        }
        IbkrGatewayReadiness::BrokerageSessionInitRequired { .. } => {
            "Gateway login succeeded; retry paper start so trade-bot can initialize the brokerage session."
                .to_string()
        }
        IbkrGatewayReadiness::LoginRequired { .. }
        | IbkrGatewayReadiness::AuthenticatedUnknownContext { .. } => {
            format!(
                "Open {login_url} on this machine and sign in, then retry the command. If you already signed in, retry paper start so trade-bot can initialize the brokerage session."
            )
        }
        IbkrGatewayReadiness::WrongEnvironment { expected, .. } => format!(
            "Sign in again at {login_url} using the correct '{}' account context",
            expected.as_str()
        ),
        IbkrGatewayReadiness::AccountMismatch { configured_account, .. } => format!(
            "Update [ibkr].account_id or sign in to expose account '{}' before retrying",
            configured_account
        ),
        IbkrGatewayReadiness::Ready { .. } => {
            "Gateway session is ready; you can proceed with paper start, bars, or order checks."
                .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{readiness_detail, readiness_next_step, spawn_gateway_process};
    use crate::config::IbkrConfig;
    use tradebot_domain::TradingEnvironment;
    use tradebot_execution::IbkrGatewayReadiness;

    #[test]
    fn readiness_messages_are_actionable_for_login_required() {
        let readiness = IbkrGatewayReadiness::LoginRequired {
            authenticated: false,
            connected: true,
            message: Some("reauthentication required".to_string()),
        };

        assert!(readiness_detail(&readiness).contains("reauthentication required"));
        assert!(readiness_next_step(&readiness, "https://localhost:5152").contains("sign in"));
    }

    #[test]
    fn readiness_messages_include_expected_environment() {
        let readiness = IbkrGatewayReadiness::WrongEnvironment {
            expected: TradingEnvironment::Paper,
            actual: TradingEnvironment::Live,
        };

        assert!(readiness_detail(&readiness).contains("expected 'paper'"));
        assert!(readiness_next_step(&readiness, "https://localhost:5152").contains("paper"));
    }

    #[test]
    fn launcher_requires_explicit_gateway_command() {
        let error = spawn_gateway_process(&IbkrConfig::default()).expect_err("missing command");
        assert!(error.to_string().contains("gateway_command"));
    }
}
