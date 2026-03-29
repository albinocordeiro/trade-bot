mod fair_value_gap;
mod manifest;
mod moving_average_crossover;
mod opening_box_rejection;
mod registry;
mod strategy;
mod trade_management;

pub use fair_value_gap::{FairValueGapConfig, FairValueGapEntryModel, FairValueGapStrategy};
pub use manifest::{
    CURRENT_STRATEGY_MANIFEST_VERSION, FAIR_VALUE_GAP_STRATEGY_KIND,
    MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND, OPENING_BOX_REJECTION_STRATEGY_KIND, StrategyManifest,
};
pub use moving_average_crossover::{MovingAverageCrossoverConfig, MovingAverageCrossoverStrategy};
pub use opening_box_rejection::{OpeningBoxRejectionConfig, OpeningBoxRejectionStrategy};
pub use registry::{StrategyFactory, StrategyRegistry};
pub use strategy::{
    FairValueGapOverlay, FairValueGapOverlayKind, Strategy, StrategyContext,
    StrategyOverlaySnapshot,
};
pub use trade_management::TradeManagementConfig;
