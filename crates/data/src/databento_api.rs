use crate::ImportedBar;
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use csv::ReaderBuilder;
use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::json;
use tradebot_domain::{Bar, ContractRoot, InstrumentId, Timeframe};

const DATABENTO_HISTORICAL_URL: &str = "https://hist.databento.com/v0/timeseries.get_range";

#[derive(Clone, Debug, PartialEq)]
pub struct DatabentoImportRequest {
    pub root: ContractRoot,
    pub timeframe: Timeframe,
    pub dataset: String,
    pub continuous_symbol: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct DatabentoHistoricalApi {
    api_key: String,
    client: Client,
}

impl DatabentoHistoricalApi {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self { api_key: api_key.into(), client: Client::new() }
    }

    pub fn import_range(&self, request: &DatabentoImportRequest) -> Result<Vec<ImportedBar>> {
        let start = request
            .start
            .timestamp_nanos_opt()
            .context("invalid start timestamp for Databento request")?
            .to_string();
        let end = request
            .end
            .timestamp_nanos_opt()
            .context("invalid end timestamp for Databento request")?
            .to_string();
        let response = self
            .client
            .post(DATABENTO_HISTORICAL_URL)
            .basic_auth(&self.api_key, Some(""))
            .form(&[
                ("dataset", request.dataset.as_str()),
                ("schema", schema_for_timeframe(request.timeframe)?),
                ("encoding", "csv"),
                ("compression", "none"),
                ("stype_in", "continuous"),
                ("stype_out", "instrument_id"),
                ("symbols", request.continuous_symbol.as_str()),
                ("start", start.as_str()),
                ("end", end.as_str()),
            ])
            .send()
            .context("Databento timeseries request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_else(|_| "<unreadable body>".to_string());
            bail!("Databento request failed with {status}: {body}");
        }

        let body = response.text().context("failed to read Databento CSV response")?;
        let mut csv = ReaderBuilder::new().flexible(true).from_reader(body.as_bytes());
        let mut imported = Vec::new();

        for row in csv.deserialize::<OhlcvCsvRecord>() {
            imported.push(convert_record(request, &row?)?);
        }

        Ok(imported)
    }
}

#[derive(Clone, Debug, Deserialize)]
struct OhlcvCsvRecord {
    ts_event: String,
    open: String,
    high: String,
    low: String,
    close: String,
    volume: u64,
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    instrument_id: Option<u32>,
}

fn schema_for_timeframe(timeframe: Timeframe) -> Result<&'static str> {
    match timeframe {
        Timeframe::OneMinute => Ok("ohlcv-1m"),
        Timeframe::FiveMinutes => bail!("Databento import supports 1m bars only in phase 1"),
    }
}

fn convert_record(
    request: &DatabentoImportRequest,
    record: &OhlcvCsvRecord,
) -> Result<ImportedBar> {
    let timestamp = parse_timestamp(&record.ts_event)?;
    let symbol = if record.symbol.is_empty() {
        request.continuous_symbol.clone()
    } else {
        record.symbol.clone()
    };

    Ok(ImportedBar {
        source: "databento_historical".to_string(),
        vendor_symbol: symbol.clone(),
        raw_payload: json!({
            "dataset": request.dataset,
            "symbol": symbol,
            "instrument_id": record.instrument_id,
            "ts_event": record.ts_event,
            "open": record.open,
            "high": record.high,
            "low": record.low,
            "close": record.close,
            "volume": record.volume
        })
        .to_string(),
        bar: Bar {
            instrument: InstrumentId::Continuous(request.root),
            root: request.root,
            timeframe: request.timeframe,
            timestamp,
            open: parse_price(&record.open)?,
            high: parse_price(&record.high)?,
            low: parse_price(&record.low)?,
            close: parse_price(&record.close)?,
            volume: record.volume,
        },
    })
}

fn parse_timestamp(value: &str) -> Result<DateTime<Utc>> {
    if let Ok(nanos) = value.parse::<i64>() {
        return Ok(DateTime::from_timestamp_nanos(nanos));
    }

    Ok(DateTime::parse_from_rfc3339(value)
        .with_context(|| format!("invalid timestamp {value}"))?
        .with_timezone(&Utc))
}

fn parse_price(value: &str) -> Result<f64> {
    if value.contains('.') {
        return value.parse::<f64>().with_context(|| format!("invalid decimal price {value}"));
    }

    let raw = value.parse::<i64>().with_context(|| format!("invalid fixed-point price {value}"))?;
    Ok(raw as f64 / 1_000_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::{DatabentoImportRequest, parse_price, parse_timestamp, schema_for_timeframe};
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{ContractRoot, Timeframe};

    #[test]
    fn maps_supported_timeframes() {
        assert_eq!(schema_for_timeframe(Timeframe::OneMinute).unwrap(), "ohlcv-1m");
        assert!(schema_for_timeframe(Timeframe::FiveMinutes).is_err());
    }

    #[test]
    fn stores_continuous_symbol_request() {
        let request = DatabentoImportRequest {
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            dataset: "GLBX.MDP3".into(),
            continuous_symbol: "MES.c.0".into(),
            start: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 3, 9, 14, 10, 0).unwrap(),
        };

        assert_eq!(request.continuous_symbol, "MES.c.0");
    }

    #[test]
    fn parses_both_csv_price_shapes() {
        assert_eq!(parse_price("5626.75").unwrap(), 5626.75);
        assert_eq!(parse_price("5626750000000").unwrap(), 5626.75);
    }

    #[test]
    fn parses_both_timestamp_shapes() {
        let expected = Utc.with_ymd_and_hms(2026, 3, 13, 0, 0, 0).unwrap();
        let nanos = parse_timestamp(&expected.timestamp_nanos_opt().unwrap().to_string()).unwrap();
        let text = parse_timestamp("2026-03-13T00:00:00Z").unwrap();

        assert_eq!(nanos, text);
    }
}
