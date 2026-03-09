use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tradebot_domain::{Bar, ContractRoot, InstrumentId, Timeframe};
use tradebot_engine::{HistoricalDataRequest, HistoricalDataSource};

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedBar {
    pub source: String,
    pub vendor_symbol: String,
    pub raw_payload: String,
    pub bar: Bar,
}

#[derive(Clone, Debug)]
pub struct DatabentoHistoricalSource {
    catalog_dir: PathBuf,
}

impl DatabentoHistoricalSource {
    pub fn new(catalog_dir: impl Into<PathBuf>) -> Self {
        Self { catalog_dir: catalog_dir.into() }
    }

    pub fn load_imported_bars(&self, request: &HistoricalDataRequest) -> Result<Vec<ImportedBar>> {
        let path = self.dataset_path(request.root, request.timeframe);
        let contents = fs::read_to_string(&path)
            .with_context(|| format!("failed to read Databento export {}", path.display()))?;

        let mut rows = Vec::new();
        for (index, line) in contents.lines().enumerate() {
            if index == 0 || line.trim().is_empty() {
                continue;
            }

            let bar = parse_row(line, request.timeframe)?;
            if bar.bar.timestamp < request.start || bar.bar.timestamp > request.end {
                continue;
            }
            if bar.bar.root != request.root {
                continue;
            }

            rows.push(bar);
        }

        Ok(rows)
    }

    fn dataset_path(&self, root: ContractRoot, timeframe: Timeframe) -> PathBuf {
        self.catalog_dir.join(format!("{}_{}.csv", root.as_str().to_lowercase(), timeframe.label()))
    }

    #[allow(dead_code)]
    pub fn dataset_exists(&self, root: ContractRoot, timeframe: Timeframe) -> bool {
        Path::new(&self.dataset_path(root, timeframe)).exists()
    }
}

impl HistoricalDataSource for DatabentoHistoricalSource {
    fn load_bars(&self, request: &HistoricalDataRequest) -> Result<Vec<Bar>> {
        Ok(self.load_imported_bars(request)?.into_iter().map(|row| row.bar).collect())
    }
}

fn parse_row(line: &str, timeframe: Timeframe) -> Result<ImportedBar> {
    let fields: Vec<_> = line.split(',').map(str::trim).collect();
    let timestamp = DateTime::parse_from_rfc3339(fields.first().context("row missing timestamp")?)
        .context("invalid timestamp")?
        .with_timezone(&Utc);
    let symbol = *fields.get(1).context("row missing symbol")?;
    let root = parse_root(symbol)?;
    let open = parse_number(fields.get(2), "open")?;
    let high = parse_number(fields.get(3), "high")?;
    let low = parse_number(fields.get(4), "low")?;
    let close = parse_number(fields.get(5), "close")?;
    let volume =
        fields.get(6).context("row missing volume")?.parse::<u64>().context("invalid volume")?;

    Ok(ImportedBar {
        source: "databento_csv".to_string(),
        vendor_symbol: symbol.to_string(),
        raw_payload: line.to_string(),
        bar: Bar {
            instrument: InstrumentId::Continuous(root),
            root,
            timeframe,
            timestamp,
            open,
            high,
            low,
            close,
            volume,
        },
    })
}

fn parse_root(symbol: &str) -> Result<ContractRoot> {
    if symbol.starts_with("MES") {
        Ok(ContractRoot::Mes)
    } else if symbol.starts_with("MNQ") {
        Ok(ContractRoot::Mnq)
    } else {
        anyhow::bail!("unsupported Databento root {symbol}");
    }
}

fn parse_number(field: Option<&&str>, label: &str) -> Result<f64> {
    field
        .context(format!("row missing {label}"))?
        .parse::<f64>()
        .with_context(|| format!("invalid {label}"))
}

#[cfg(test)]
mod tests {
    use super::DatabentoHistoricalSource;
    use chrono::{TimeZone, Utc};
    use std::path::PathBuf;
    use tradebot_domain::{ContractRoot, Timeframe};
    use tradebot_engine::{HistoricalDataRequest, HistoricalDataSource};

    #[test]
    fn loads_fixture_rows() {
        let source = DatabentoHistoricalSource::new(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/databento"),
        );
        let request = HistoricalDataRequest {
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            start: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 3, 9, 14, 10, 0).unwrap(),
        };

        let bars = source.load_bars(&request).unwrap();

        assert!(!bars.is_empty());
        assert!(bars.iter().all(|bar| bar.root == ContractRoot::Mes));
    }
}
