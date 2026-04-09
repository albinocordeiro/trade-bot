use crate::{
    CURRENT_STRATEGY_MANIFEST_VERSION, FAIR_VALUE_GAP_STRATEGY_KIND, FairValueGapConfig,
    FairValueGapStrategy, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND, MovingAverageCrossoverConfig,
    MovingAverageCrossoverStrategy, OPENING_BOX_REJECTION_STRATEGY_KIND, OpeningBoxRejectionConfig,
    OpeningBoxRejectionStrategy, Strategy, StrategyManifest,
};
use anyhow::{Context, Result, bail};
use std::collections::HashMap;

pub trait StrategyFactory: Send + Sync {
    fn kind(&self) -> &'static str;

    fn version(&self) -> u32 {
        CURRENT_STRATEGY_MANIFEST_VERSION
    }

    fn create(&self, manifest: &StrategyManifest) -> Result<Box<dyn Strategy>>;

    fn validate(&self, manifest: &StrategyManifest) -> Result<()>;
}

pub struct StrategyRegistry {
    factories: HashMap<&'static str, Box<dyn StrategyFactory>>,
}

impl StrategyRegistry {
    pub fn new() -> Self {
        Self { factories: HashMap::new() }
    }

    pub fn with_built_ins() -> Self {
        let mut registry = Self::new();
        registry.register(Box::new(FairValueGapFactory));
        registry.register(Box::new(MovingAverageCrossoverFactory));
        registry.register(Box::new(OpeningBoxRejectionFactory));
        registry
    }

    pub fn register(&mut self, factory: Box<dyn StrategyFactory>) {
        self.factories.insert(factory.kind(), factory);
    }

    pub fn validate(&self, manifest: &StrategyManifest) -> Result<()> {
        self.factory_for(manifest)?.validate(manifest)
    }

    pub fn create(&self, manifest: &StrategyManifest) -> Result<Box<dyn Strategy>> {
        // Each call produces a fresh runtime so backtests, replays, and optimizations
        // never share mutable strategy state across independent runs.
        self.factory_for(manifest)?.create(manifest)
    }

    fn factory_for(&self, manifest: &StrategyManifest) -> Result<&dyn StrategyFactory> {
        self.factories
            .get(manifest.kind.as_str())
            .map(|factory| factory.as_ref())
            .with_context(|| format!("unsupported strategy kind '{}'", manifest.kind))
    }
}

impl Default for StrategyRegistry {
    fn default() -> Self {
        Self::with_built_ins()
    }
}

struct FairValueGapFactory;

impl StrategyFactory for FairValueGapFactory {
    fn kind(&self) -> &'static str {
        FAIR_VALUE_GAP_STRATEGY_KIND
    }

    fn create(&self, manifest: &StrategyManifest) -> Result<Box<dyn Strategy>> {
        self.validate(manifest)?;
        let config: FairValueGapConfig = manifest.params_as()?;
        Ok(Box::new(FairValueGapStrategy::new(config)))
    }

    fn validate(&self, manifest: &StrategyManifest) -> Result<()> {
        validate_manifest_version(manifest, self.version())?;
        let _: FairValueGapConfig = manifest.params_as()?;
        Ok(())
    }
}

struct MovingAverageCrossoverFactory;

impl StrategyFactory for MovingAverageCrossoverFactory {
    fn kind(&self) -> &'static str {
        MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND
    }

    fn create(&self, manifest: &StrategyManifest) -> Result<Box<dyn Strategy>> {
        self.validate(manifest)?;
        let config: MovingAverageCrossoverConfig = manifest.params_as()?;
        Ok(Box::new(MovingAverageCrossoverStrategy::from_config(config)))
    }

    fn validate(&self, manifest: &StrategyManifest) -> Result<()> {
        validate_manifest_version(manifest, self.version())?;
        let _: MovingAverageCrossoverConfig = manifest.params_as()?;
        Ok(())
    }
}

struct OpeningBoxRejectionFactory;

impl StrategyFactory for OpeningBoxRejectionFactory {
    fn kind(&self) -> &'static str {
        OPENING_BOX_REJECTION_STRATEGY_KIND
    }

    fn create(&self, manifest: &StrategyManifest) -> Result<Box<dyn Strategy>> {
        self.validate(manifest)?;
        let config: OpeningBoxRejectionConfig = manifest.params_as()?;
        Ok(Box::new(OpeningBoxRejectionStrategy::new(config)))
    }

    fn validate(&self, manifest: &StrategyManifest) -> Result<()> {
        validate_manifest_version(manifest, self.version())?;
        let _: OpeningBoxRejectionConfig = manifest.params_as()?;
        Ok(())
    }
}

fn validate_manifest_version(manifest: &StrategyManifest, expected_version: u32) -> Result<()> {
    if manifest.version != expected_version {
        bail!(
            "unsupported strategy manifest version {} for kind '{}'",
            manifest.version,
            manifest.kind
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::StrategyRegistry;
    use crate::{
        CURRENT_STRATEGY_MANIFEST_VERSION, MovingAverageCrossoverConfig, StrategyContext,
        StrategyManifest,
    };
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, RiskSnapshot, Timeframe,
    };

    #[test]
    fn rejects_unknown_strategy_kind() {
        let registry = StrategyRegistry::default();
        let manifest = StrategyManifest {
            kind: "does_not_exist".to_string(),
            version: CURRENT_STRATEGY_MANIFEST_VERSION,
            params: serde_json::json!({}),
        };

        let error = match registry.create(&manifest) {
            Ok(_) => panic!("manifest should be rejected"),
            Err(error) => error,
        };

        assert!(error.to_string().contains("unsupported strategy kind"));
    }

    #[test]
    fn rejects_invalid_moving_average_params() {
        let registry = StrategyRegistry::default();
        let manifest = StrategyManifest {
            kind: "moving_average_crossover".to_string(),
            version: CURRENT_STRATEGY_MANIFEST_VERSION,
            params: serde_json::json!({ "short_window": 2 }),
        };

        let error = registry.validate(&manifest).expect_err("params should be rejected");

        assert!(error.to_string().contains("failed to deserialize params"));
    }

    #[test]
    fn creates_fresh_strategy_runtimes_from_the_same_manifest() {
        let registry = StrategyRegistry::default();
        let manifest =
            StrategyManifest::moving_average_crossover(MovingAverageCrossoverConfig::default())
                .unwrap();
        let context = StrategyContext {
            front_month: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 6 },
            },
            current_position: 0,
            risk_snapshot: RiskSnapshot::flat(1, 500.0),
        };

        let bars = [5000.0, 5001.0, 5002.0, 5001.0, 4999.0, 4998.0]
            .into_iter()
            .enumerate()
            .map(|(offset, close)| Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, offset as u32, 0).unwrap(),
                open: close,
                high: close,
                low: close,
                close,
                volume: 10,
            })
            .collect::<Vec<_>>();

        let mut first = registry.create(&manifest).unwrap();
        let mut second = registry.create(&manifest).unwrap();

        let first_signals =
            bars.iter().filter_map(|bar| first.on_bar(&context, bar)).collect::<Vec<_>>();
        let second_signals =
            bars.iter().filter_map(|bar| second.on_bar(&context, bar)).collect::<Vec<_>>();

        assert_eq!(first_signals, second_signals);
    }
}
