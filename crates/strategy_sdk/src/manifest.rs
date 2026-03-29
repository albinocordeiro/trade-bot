use crate::{FairValueGapConfig, MovingAverageCrossoverConfig, OpeningBoxRejectionConfig};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const CURRENT_STRATEGY_MANIFEST_VERSION: u32 = 1;
pub const FAIR_VALUE_GAP_STRATEGY_KIND: &str = "fair_value_gap";
pub const MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND: &str = "moving_average_crossover";
pub const OPENING_BOX_REJECTION_STRATEGY_KIND: &str = "opening_box_rejection";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrategyManifest {
    pub kind: String,
    #[serde(default = "default_manifest_version")]
    pub version: u32,
    #[serde(default = "default_manifest_params")]
    pub params: serde_json::Value,
}

impl StrategyManifest {
    pub fn new(kind: impl Into<String>, version: u32, params: impl Serialize) -> Result<Self> {
        Ok(Self {
            kind: kind.into(),
            version,
            params: serde_json::to_value(params)
                .context("failed to serialize strategy manifest params")?,
        })
    }

    pub fn new_current(kind: impl Into<String>, params: impl Serialize) -> Result<Self> {
        Self::new(kind, CURRENT_STRATEGY_MANIFEST_VERSION, params)
    }

    pub fn fair_value_gap(config: FairValueGapConfig) -> Result<Self> {
        Self::new_current(FAIR_VALUE_GAP_STRATEGY_KIND, config)
    }

    pub fn moving_average_crossover(config: MovingAverageCrossoverConfig) -> Result<Self> {
        Self::new_current(MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND, config)
    }

    pub fn opening_box_rejection(config: OpeningBoxRejectionConfig) -> Result<Self> {
        Self::new_current(OPENING_BOX_REJECTION_STRATEGY_KIND, config)
    }

    pub fn params_as<T>(&self) -> Result<T>
    where
        T: DeserializeOwned,
    {
        serde_json::from_value(self.params.clone()).with_context(|| {
            format!("failed to deserialize params for strategy kind '{}'", self.kind)
        })
    }
}

impl Default for StrategyManifest {
    fn default() -> Self {
        Self::fair_value_gap(FairValueGapConfig::default())
            .expect("default fair value gap manifest should always serialize")
    }
}

fn default_manifest_version() -> u32 {
    CURRENT_STRATEGY_MANIFEST_VERSION
}

fn default_manifest_params() -> serde_json::Value {
    serde_json::json!({})
}

#[cfg(test)]
mod tests {
    use super::{StrategyManifest, default_manifest_version};
    use crate::{FairValueGapConfig, FairValueGapEntryModel, OpeningBoxRejectionConfig};

    #[test]
    fn manifest_round_trips_fair_value_gap_params() {
        let manifest = StrategyManifest::fair_value_gap(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::InverseRetest,
            min_gap_points: 1.5,
            ..FairValueGapConfig::default()
        })
        .unwrap();

        let restored: FairValueGapConfig = manifest.params_as().unwrap();

        assert_eq!(manifest.version, default_manifest_version());
        assert_eq!(restored.entry_model, FairValueGapEntryModel::InverseRetest);
        assert_eq!(restored.min_gap_points, 1.5);
    }

    #[test]
    fn manifest_round_trips_opening_box_params() {
        let manifest = StrategyManifest::opening_box_rejection(OpeningBoxRejectionConfig {
            breakout_buffer_points: 0.5,
            max_retest_bars: 12,
            ..OpeningBoxRejectionConfig::default()
        })
        .unwrap();

        let restored: OpeningBoxRejectionConfig = manifest.params_as().unwrap();

        assert_eq!(manifest.version, default_manifest_version());
        assert_eq!(restored.breakout_buffer_points, 0.5);
        assert_eq!(restored.max_retest_bars, 12);
    }
}
