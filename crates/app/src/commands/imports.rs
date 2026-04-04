use crate::config::AppConfig;
use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use tradebot_data::{DatabentoHistoricalApi, DatabentoImportRequest};
use tradebot_domain::{ContractRoot, Timeframe};
use tradebot_storage::SqliteRepository;

use super::optimization;

pub(super) fn import_databento(
    root: ContractRoot,
    timeframe: Timeframe,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<usize> {
    let api = DatabentoHistoricalApi::new(config.secrets.databento_api_key()?.to_string());
    let imported = api.import_range(&DatabentoImportRequest {
        root,
        timeframe,
        dataset: config.databento.dataset.clone(),
        continuous_symbol: config.databento.continuous_symbol(root).to_string(),
        start,
        end,
    })?;

    if imported.is_empty() {
        bail!("Databento returned no bars for the requested range");
    }

    optimization::persist_imported_bars(repository, imported)
}
