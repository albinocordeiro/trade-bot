use crate::{
    FairValueGapOverlay, FairValueGapOverlayKind, Strategy, StrategyContext,
    StrategyOverlaySnapshot, TradeManagementConfig,
};
use chrono::NaiveTime;
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use tradebot_domain::{Bar, Signal, SignalSide, StrategyDecision, Timeframe};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FairValueGapEntryModel {
    StandardRetest,
    InverseRetest,
    PrimaryRespectSecondaryInverseContinuation,
}

impl FairValueGapEntryModel {
    pub fn label(self) -> &'static str {
        match self {
            Self::StandardRetest => "Standard retest",
            Self::InverseRetest => "Inverse retest",
            Self::PrimaryRespectSecondaryInverseContinuation => "Primary respect -> secondary IFVG",
        }
    }
}

impl Default for FairValueGapEntryModel {
    fn default() -> Self {
        Self::StandardRetest
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FairValueGapConfig {
    pub entry_model: FairValueGapEntryModel,
    pub min_gap_points: f64,
    pub min_displacement_points: f64,
    pub max_gap_age_bars: usize,
    pub entry_level_ratio: f64,
    pub setup_timeframe_minutes: usize,
    pub confirmation_timeframe_minutes: usize,
    pub entry_window_start_et: NaiveTime,
    pub entry_window_end_et: NaiveTime,
    #[serde(default)]
    pub trade_management: TradeManagementConfig,
}

impl Default for FairValueGapConfig {
    fn default() -> Self {
        Self {
            entry_model: FairValueGapEntryModel::StandardRetest,
            min_gap_points: 2.0,
            min_displacement_points: 4.0,
            max_gap_age_bars: 12,
            entry_level_ratio: 0.5,
            setup_timeframe_minutes: 1,
            confirmation_timeframe_minutes: 1,
            entry_window_start_et: NaiveTime::from_hms_opt(9, 30, 0).expect("valid default time"),
            entry_window_end_et: NaiveTime::from_hms_opt(11, 0, 0).expect("valid default time"),
            trade_management: TradeManagementConfig::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FairValueGapStrategy {
    config: FairValueGapConfig,
    resolved_timeframes: Option<ResolvedTimeframes>,
    setup_aggregator: Option<BarAggregator>,
    confirmation_aggregator: Option<BarAggregator>,
    recent_setup_bars: VecDeque<AggregatedBar>,
    active_gaps: VecDeque<ActiveGap>,
    recent_confirmation_bars: VecDeque<AggregatedBar>,
    secondary_gaps: VecDeque<ActiveGap>,
    processed_setup_bars: usize,
    processed_confirmation_bars: usize,
}

impl FairValueGapStrategy {
    pub fn new(config: FairValueGapConfig) -> Self {
        Self {
            config,
            resolved_timeframes: None,
            setup_aggregator: None,
            confirmation_aggregator: None,
            recent_setup_bars: VecDeque::with_capacity(3),
            active_gaps: VecDeque::new(),
            recent_confirmation_bars: VecDeque::with_capacity(3),
            secondary_gaps: VecDeque::new(),
            processed_setup_bars: 0,
            processed_confirmation_bars: 0,
        }
    }

    fn ensure_timeframes(&mut self, source_timeframe: Timeframe) {
        if self.resolved_timeframes.is_some() {
            return;
        }

        let source_minutes = timeframe_minutes(source_timeframe);
        let setup_minutes =
            normalize_requested_minutes(self.config.setup_timeframe_minutes, source_minutes);
        let confirmation_minutes = normalize_requested_minutes(
            self.config.confirmation_timeframe_minutes.min(setup_minutes),
            source_minutes,
        )
        .min(setup_minutes);
        let resolved = ResolvedTimeframes { setup_minutes, confirmation_minutes };

        self.setup_aggregator = Some(BarAggregator::new(resolved.setup_minutes / source_minutes));
        self.confirmation_aggregator =
            Some(BarAggregator::new(resolved.confirmation_minutes / source_minutes));
        self.resolved_timeframes = Some(resolved);
    }

    fn confirmation_signal(&mut self, confirmation_bar: &AggregatedBar) -> Option<Signal> {
        if self.config.entry_model
            == FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation
        {
            return self.primary_secondary_continuation_signal(confirmation_bar);
        }

        let resolved = self.resolved_timeframes?;
        let entry_allowed = entry_window_contains(
            confirmation_bar.timestamp,
            self.config.entry_window_start_et,
            self.config.entry_window_end_et,
        );

        let require_directional_confirmation =
            resolved.confirmation_minutes < resolved.setup_minutes;
        let signal = if entry_allowed {
            self.try_emit_signal(confirmation_bar, resolved, require_directional_confirmation)
        } else {
            None
        };

        // Inverse mode promotes failed FVGs into opposite-side entry zones, but never on the same
        // bar that produced the entry signal candidate. That keeps the lifecycle explicit:
        // retest existing inverted gaps first, then allow pending FVGs to invert.
        if self.config.entry_model == FairValueGapEntryModel::InverseRetest {
            self.update_inversions(confirmation_bar);
        }

        signal
    }

    fn primary_secondary_continuation_signal(
        &mut self,
        confirmation_bar: &AggregatedBar,
    ) -> Option<Signal> {
        let resolved = self.resolved_timeframes?;
        let entry_allowed = entry_window_contains(
            confirmation_bar.timestamp,
            self.config.entry_window_start_et,
            self.config.entry_window_end_et,
        );

        self.update_primary_respects(confirmation_bar);
        self.expire_secondary_gaps();

        let Some(primary_side) = self.active_primary_direction() else {
            self.recent_confirmation_bars.clear();
            self.secondary_gaps.clear();
            return None;
        };

        self.processed_confirmation_bars += 1;
        self.recent_confirmation_bars.push_back(confirmation_bar.clone());
        if self.recent_confirmation_bars.len() > 3 {
            self.recent_confirmation_bars.pop_front();
        }
        self.detect_secondary_gap();
        self.update_secondary_inversions(confirmation_bar);

        if !entry_allowed {
            return None;
        }

        let matching_gap_index = self.secondary_gaps.iter().position(|gap| {
            gap.signal_side(FairValueGapEntryModel::InverseRetest) == Some(primary_side)
                && gap.continuation_breaks_edge(confirmation_bar, primary_side)
        })?;
        let gap = self
            .secondary_gaps
            .remove(matching_gap_index)
            .expect("secondary gap index derived from the active list");

        self.consume_primary_gap(primary_side);
        self.recent_confirmation_bars.clear();
        self.secondary_gaps.clear();

        Some(Signal {
            strategy_name: self.name().to_string(),
            root: confirmation_bar.root,
            timeframe: confirmation_bar.source_timeframe,
            side: primary_side,
            confidence: gap.confidence(confirmation_bar),
            rationale: gap.primary_secondary_rationale(confirmation_bar, resolved, primary_side),
            generated_at: confirmation_bar.timestamp,
        })
    }

    fn try_emit_signal(
        &mut self,
        confirmation_bar: &AggregatedBar,
        resolved: ResolvedTimeframes,
        require_directional_confirmation: bool,
    ) -> Option<Signal> {
        let matching_gap_index = self.active_gaps.iter().position(|gap| {
            let Some(signal_side) = gap.signal_side(self.config.entry_model) else {
                return false;
            };
            gap.touches_entry(confirmation_bar)
                && (!require_directional_confirmation
                    || gap.has_directional_confirmation(confirmation_bar, signal_side))
        })?;
        let gap = self
            .active_gaps
            .remove(matching_gap_index)
            .expect("gap index derived from active gap list");
        let signal_side =
            gap.signal_side(self.config.entry_model).expect("selected gap must be signalable");

        Some(Signal {
            strategy_name: self.name().to_string(),
            root: confirmation_bar.root,
            timeframe: confirmation_bar.source_timeframe,
            side: signal_side,
            confidence: gap.confidence(confirmation_bar),
            rationale: gap.rationale(confirmation_bar, resolved, self.config.entry_model),
            generated_at: confirmation_bar.timestamp,
        })
    }

    fn update_inversions(&mut self, confirmation_bar: &AggregatedBar) {
        for gap in &mut self.active_gaps {
            if gap.should_invert(confirmation_bar) {
                gap.invert(confirmation_bar.timestamp);
            }
        }
    }

    fn update_primary_respects(&mut self, confirmation_bar: &AggregatedBar) {
        for gap in &mut self.active_gaps {
            if gap.is_invalidated_for_primary(confirmation_bar) {
                gap.invalidate();
                continue;
            }
            if gap.can_be_respected_by(confirmation_bar) {
                gap.respect(confirmation_bar.timestamp);
            }
        }
        self.active_gaps.retain(|gap| !matches!(gap.state, GapState::Invalidated));
    }

    // Only one respected higher-timeframe gap should drive the lower-timeframe IFVG watch at a
    // time. Returning the first respected side keeps the continuation model deterministic.
    fn active_primary_direction(&self) -> Option<SignalSide> {
        self.active_gaps.iter().find_map(ActiveGap::respected_side)
    }

    fn consume_primary_gap(&mut self, side: SignalSide) {
        if let Some(index) =
            self.active_gaps.iter().position(|gap| gap.respected_side() == Some(side))
        {
            self.active_gaps.remove(index);
        }
    }

    fn detect_secondary_gap(&mut self) {
        if self.recent_confirmation_bars.len() < 3 {
            return;
        }

        let bars = self.recent_confirmation_bars.make_contiguous();
        if let Some(gap) = detect_gap(
            &self.config,
            self.processed_confirmation_bars,
            bars[0].clone(),
            bars[1].clone(),
            bars[2].clone(),
        ) {
            self.secondary_gaps.push_back(gap);
        }
    }

    fn update_secondary_inversions(&mut self, confirmation_bar: &AggregatedBar) {
        for gap in &mut self.secondary_gaps {
            if gap.should_invert(confirmation_bar) {
                gap.invert(confirmation_bar.timestamp);
            }
        }
    }

    fn ingest_setup_bar(&mut self, setup_bar: AggregatedBar) {
        self.processed_setup_bars += 1;
        self.expire_aged_gaps();

        self.recent_setup_bars.push_back(setup_bar);
        if self.recent_setup_bars.len() > 3 {
            self.recent_setup_bars.pop_front();
        }
        if self.recent_setup_bars.len() < 3 {
            return;
        }

        let bars = self.recent_setup_bars.make_contiguous();
        if let Some(gap) = detect_gap(
            &self.config,
            self.processed_setup_bars,
            bars[0].clone(),
            bars[1].clone(),
            bars[2].clone(),
        ) {
            self.active_gaps.push_back(gap);
        }
    }

    fn expire_aged_gaps(&mut self) {
        let max_gap_age = self.config.max_gap_age_bars.max(1);
        self.active_gaps.retain(|gap| {
            self.processed_setup_bars.saturating_sub(gap.detected_on_setup_bar) < max_gap_age
        });
    }

    fn expire_secondary_gaps(&mut self) {
        let max_gap_age = self.config.max_gap_age_bars.max(1);
        self.secondary_gaps.retain(|gap| {
            self.processed_confirmation_bars.saturating_sub(gap.detected_on_setup_bar) < max_gap_age
        });
    }
}

impl Strategy for FairValueGapStrategy {
    fn name(&self) -> &'static str {
        match self.config.entry_model {
            FairValueGapEntryModel::StandardRetest => "fair_value_gap",
            FairValueGapEntryModel::InverseRetest => "inverse_fair_value_gap",
            FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation => {
                "primary_fvg_secondary_ifvg_continuation"
            }
        }
    }

    fn on_bar(&mut self, _context: &StrategyContext, bar: &Bar) -> Option<StrategyDecision> {
        self.ensure_timeframes(bar.timeframe);

        // Confirmation runs first so a completed setup bar cannot both create a new FVG and
        // immediately consume it on the same close. That keeps the lifecycle readable:
        // detect on completed setup bars, then wait for a later confirmation touch.
        let signal = self
            .confirmation_aggregator
            .as_mut()
            .and_then(|aggregator| aggregator.push(bar))
            .and_then(|confirmation_bar| self.confirmation_signal(&confirmation_bar));

        // Setup detection is a separate phase that only reacts to completed higher-timeframe bars.
        // Lower-timeframe confirmations can arrive between these setup closes.
        if let Some(setup_bar) =
            self.setup_aggregator.as_mut().and_then(|aggregator| aggregator.push(bar))
        {
            self.ingest_setup_bar(setup_bar);
        }

        signal.map(|signal| {
            let (stop_loss, take_profit) =
                self.config.trade_management.exit_levels(bar.close, signal.side);
            StrategyDecision { signal, stop_loss, take_profit }
        })
    }

    fn overlay_snapshot(&self) -> StrategyOverlaySnapshot {
        let mut fair_value_gaps =
            self.active_gaps.iter().filter_map(ActiveGap::primary_overlay).collect::<Vec<_>>();
        fair_value_gaps.extend(self.secondary_gaps.iter().filter_map(ActiveGap::secondary_overlay));

        StrategyOverlaySnapshot { fair_value_gaps }
    }
}

#[derive(Clone, Copy, Debug)]
struct ResolvedTimeframes {
    setup_minutes: usize,
    confirmation_minutes: usize,
}

#[derive(Clone, Debug)]
struct BarAggregator {
    bars_per_bucket: usize,
    current: Option<AggregatedBar>,
    current_count: usize,
}

impl BarAggregator {
    fn new(bars_per_bucket: usize) -> Self {
        Self { bars_per_bucket: bars_per_bucket.max(1), current: None, current_count: 0 }
    }

    fn push(&mut self, bar: &Bar) -> Option<AggregatedBar> {
        if self.current.is_none() {
            self.current = Some(AggregatedBar::from_source(bar));
            self.current_count = 1;
        } else if let Some(current) = &mut self.current {
            current.extend(bar);
            self.current_count += 1;
        }

        if self.current_count < self.bars_per_bucket {
            return None;
        }

        self.current_count = 0;
        self.current.take()
    }
}

#[derive(Clone, Debug)]
struct AggregatedBar {
    root: tradebot_domain::ContractRoot,
    source_timeframe: Timeframe,
    timestamp: chrono::DateTime<chrono::Utc>,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: u64,
}

impl AggregatedBar {
    fn from_source(bar: &Bar) -> Self {
        Self {
            root: bar.root,
            source_timeframe: bar.timeframe,
            timestamp: bar.timestamp,
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume,
        }
    }

    fn extend(&mut self, bar: &Bar) {
        self.timestamp = bar.timestamp;
        self.high = self.high.max(bar.high);
        self.low = self.low.min(bar.low);
        self.close = bar.close;
        self.volume = self.volume.saturating_add(bar.volume);
    }

    fn body_size(&self) -> f64 {
        (self.close - self.open).abs()
    }

    fn is_bullish(&self) -> bool {
        self.close > self.open
    }

    fn is_bearish(&self) -> bool {
        self.close < self.open
    }
}

#[derive(Clone, Debug)]
struct ActiveGap {
    detected_at: chrono::DateTime<chrono::Utc>,
    side: SignalSide,
    lower_bound: f64,
    upper_bound: f64,
    entry_level: f64,
    gap_size: f64,
    displacement_points: f64,
    detected_on_setup_bar: usize,
    state: GapState,
}

#[derive(Clone, Debug)]
enum GapState {
    Pending,
    Respected,
    Inverted { inverted_at: chrono::DateTime<chrono::Utc> },
    Invalidated,
}

impl ActiveGap {
    fn primary_overlay(&self) -> Option<FairValueGapOverlay> {
        let kind = match self.state {
            GapState::Pending => FairValueGapOverlayKind::Primary,
            GapState::Respected => FairValueGapOverlayKind::PrimaryRespected,
            GapState::Inverted { .. } => FairValueGapOverlayKind::Inverse,
            GapState::Invalidated => return None,
        };

        Some(self.overlay(kind))
    }

    fn secondary_overlay(&self) -> Option<FairValueGapOverlay> {
        let kind = match self.state {
            GapState::Pending => FairValueGapOverlayKind::Secondary,
            GapState::Inverted { .. } => FairValueGapOverlayKind::SecondaryInverse,
            GapState::Respected | GapState::Invalidated => return None,
        };

        Some(self.overlay(kind))
    }

    fn overlay(&self, kind: FairValueGapOverlayKind) -> FairValueGapOverlay {
        FairValueGapOverlay {
            detected_at: self.detected_at,
            lower_bound: self.lower_bound,
            upper_bound: self.upper_bound,
            side: self.side,
            kind,
        }
    }

    fn touches_entry(&self, bar: &AggregatedBar) -> bool {
        bar.low <= self.entry_level && bar.high >= self.entry_level
    }

    fn signal_side(&self, entry_model: FairValueGapEntryModel) -> Option<SignalSide> {
        match (entry_model, &self.state) {
            (FairValueGapEntryModel::StandardRetest, GapState::Pending) => Some(self.side),
            (FairValueGapEntryModel::InverseRetest, GapState::Inverted { .. }) => {
                Some(opposite_side(self.side))
            }
            (
                FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation,
                GapState::Inverted { .. },
            ) => Some(opposite_side(self.side)),
            _ => None,
        }
    }

    fn has_directional_confirmation(&self, bar: &AggregatedBar, signal_side: SignalSide) -> bool {
        match signal_side {
            SignalSide::Long => bar.close >= self.entry_level && bar.close > bar.open,
            SignalSide::Short => bar.close <= self.entry_level && bar.close < bar.open,
        }
    }

    fn should_invert(&self, bar: &AggregatedBar) -> bool {
        matches!(self.state, GapState::Pending)
            && match self.side {
                SignalSide::Long => bar.close < self.lower_bound,
                SignalSide::Short => bar.close > self.upper_bound,
            }
    }

    fn is_invalidated_for_primary(&self, bar: &AggregatedBar) -> bool {
        matches!(self.state, GapState::Pending | GapState::Respected)
            && match self.side {
                SignalSide::Long => bar.close < self.lower_bound,
                SignalSide::Short => bar.close > self.upper_bound,
            }
    }

    fn can_be_respected_by(&self, bar: &AggregatedBar) -> bool {
        matches!(self.state, GapState::Pending)
            && self.touches_entry(bar)
            && self.has_directional_confirmation(bar, self.side)
    }

    fn invert(&mut self, timestamp: chrono::DateTime<chrono::Utc>) {
        self.state = GapState::Inverted { inverted_at: timestamp };
    }

    fn respect(&mut self, timestamp: chrono::DateTime<chrono::Utc>) {
        let _ = timestamp;
        self.state = GapState::Respected;
    }

    fn invalidate(&mut self) {
        self.state = GapState::Invalidated;
    }

    fn respected_side(&self) -> Option<SignalSide> {
        matches!(self.state, GapState::Respected).then_some(self.side)
    }

    fn continuation_breaks_edge(&self, bar: &AggregatedBar, signal_side: SignalSide) -> bool {
        match signal_side {
            SignalSide::Long => bar.close > self.upper_bound && bar.is_bullish(),
            SignalSide::Short => bar.close < self.lower_bound && bar.is_bearish(),
        }
    }

    fn confidence(&self, bar: &AggregatedBar) -> f64 {
        ((self.gap_size + self.displacement_points) / bar.close.abs().max(1.0)).min(1.0)
    }

    fn rationale(
        &self,
        confirmation_bar: &AggregatedBar,
        resolved: ResolvedTimeframes,
        entry_model: FairValueGapEntryModel,
    ) -> String {
        let confirmation_mode = if resolved.confirmation_minutes < resolved.setup_minutes {
            "directional confirmation"
        } else {
            "same-timeframe retest"
        };
        match (&self.state, entry_model) {
            (GapState::Inverted { inverted_at }, FairValueGapEntryModel::InverseRetest) => format!(
                "ifvg_retest side={} | original={} | setup={}m | confirm={}m | gap {:.2}-{:.2} | entry {:.2} | inverted_at={} | {} on {}m close",
                signal_side_label(opposite_side(self.side)),
                signal_side_label(self.side),
                resolved.setup_minutes,
                resolved.confirmation_minutes,
                self.lower_bound,
                self.upper_bound,
                self.entry_level,
                inverted_at.format("%Y-%m-%d %H:%M"),
                confirmation_mode,
                resolved
                    .confirmation_minutes
                    .max(timeframe_minutes(confirmation_bar.source_timeframe))
            ),
            _ => format!(
                "fvg_retest side={} | setup={}m | confirm={}m | gap {:.2}-{:.2} | entry {:.2} | {} on {}m close",
                signal_side_label(self.side),
                resolved.setup_minutes,
                resolved.confirmation_minutes,
                self.lower_bound,
                self.upper_bound,
                self.entry_level,
                confirmation_mode,
                resolved
                    .confirmation_minutes
                    .max(timeframe_minutes(confirmation_bar.source_timeframe))
            ),
        }
    }

    fn primary_secondary_rationale(
        &self,
        confirmation_bar: &AggregatedBar,
        resolved: ResolvedTimeframes,
        primary_side: SignalSide,
    ) -> String {
        format!(
            "primary_respect_secondary_ifvg side={} | primary_setup={}m | secondary={}m | secondary_ifvg {:.2}-{:.2} | continuation close beyond edge on {}m bar",
            signal_side_label(primary_side),
            resolved.setup_minutes,
            resolved.confirmation_minutes,
            self.lower_bound,
            self.upper_bound,
            resolved.confirmation_minutes.max(timeframe_minutes(confirmation_bar.source_timeframe))
        )
    }
}

fn detect_gap(
    config: &FairValueGapConfig,
    setup_bar_index: usize,
    first: AggregatedBar,
    middle: AggregatedBar,
    third: AggregatedBar,
) -> Option<ActiveGap> {
    if middle.body_size() < config.min_displacement_points.max(0.0) {
        return None;
    }

    let min_gap_points = config.min_gap_points.max(0.0);
    if middle.is_bullish() {
        let gap_size = third.low - first.high;
        if gap_size >= min_gap_points {
            return Some(build_gap(GapBuildInput {
                side: SignalSide::Long,
                lower_bound: first.high,
                upper_bound: third.low,
                gap_size,
                displacement_points: middle.body_size(),
                entry_level_ratio: config.entry_level_ratio,
                detected_on_setup_bar: setup_bar_index,
                detected_at: third.timestamp,
            }));
        }
    }

    if middle.is_bearish() {
        let gap_size = first.low - third.high;
        if gap_size >= min_gap_points {
            return Some(build_gap(GapBuildInput {
                side: SignalSide::Short,
                lower_bound: third.high,
                upper_bound: first.low,
                gap_size,
                displacement_points: middle.body_size(),
                entry_level_ratio: config.entry_level_ratio,
                detected_on_setup_bar: setup_bar_index,
                detected_at: third.timestamp,
            }));
        }
    }

    None
}

struct GapBuildInput {
    side: SignalSide,
    lower_bound: f64,
    upper_bound: f64,
    gap_size: f64,
    displacement_points: f64,
    entry_level_ratio: f64,
    detected_on_setup_bar: usize,
    detected_at: chrono::DateTime<chrono::Utc>,
}

fn build_gap(input: GapBuildInput) -> ActiveGap {
    let entry_level = input.lower_bound
        + ((input.upper_bound - input.lower_bound) * input.entry_level_ratio.clamp(0.0, 1.0));
    ActiveGap {
        detected_at: input.detected_at,
        side: input.side,
        lower_bound: input.lower_bound,
        upper_bound: input.upper_bound,
        entry_level,
        gap_size: input.gap_size,
        displacement_points: input.displacement_points,
        detected_on_setup_bar: input.detected_on_setup_bar,
        state: GapState::Pending,
    }
}

fn normalize_requested_minutes(requested_minutes: usize, source_minutes: usize) -> usize {
    let requested_minutes = requested_minutes.max(source_minutes);
    let remainder = requested_minutes % source_minutes;
    if remainder == 0 {
        requested_minutes
    } else {
        requested_minutes + (source_minutes - remainder)
    }
}

fn timeframe_minutes(timeframe: Timeframe) -> usize {
    match timeframe {
        Timeframe::OneMinute => 1,
        Timeframe::FiveMinutes => 5,
    }
}

fn signal_side_label(side: SignalSide) -> &'static str {
    match side {
        SignalSide::Long => "long",
        SignalSide::Short => "short",
    }
}

fn opposite_side(side: SignalSide) -> SignalSide {
    match side {
        SignalSide::Long => SignalSide::Short,
        SignalSide::Short => SignalSide::Long,
    }
}

fn entry_window_contains(
    timestamp: chrono::DateTime<chrono::Utc>,
    start_time_et: NaiveTime,
    end_time_et: NaiveTime,
) -> bool {
    let local_time = timestamp.with_timezone(&New_York).time();
    if start_time_et <= end_time_et {
        local_time >= start_time_et && local_time <= end_time_et
    } else {
        local_time >= start_time_et || local_time <= end_time_et
    }
}

#[cfg(test)]
mod tests {
    use super::{FairValueGapConfig, FairValueGapEntryModel, FairValueGapStrategy};
    use crate::{Strategy, StrategyContext};
    use chrono::{Duration, NaiveTime, TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, RiskSnapshot, SignalSide,
        Timeframe,
    };

    #[test]
    fn emits_long_signal_on_same_timeframe_gap_retest() {
        let mut strategy = FairValueGapStrategy::new(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::StandardRetest,
            entry_window_start_et: NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
            entry_window_end_et: NaiveTime::from_hms_opt(23, 59, 59).unwrap(),
            ..FairValueGapConfig::default()
        });
        let context = strategy_context();

        assert!(strategy.on_bar(&context, &bar(0, 100.0, 102.0, 99.0, 101.0)).is_none());
        assert!(strategy.on_bar(&context, &bar(1, 101.0, 107.0, 101.0, 106.0)).is_none());
        assert!(strategy.on_bar(&context, &bar(2, 107.0, 110.0, 105.0, 109.0)).is_none());

        let signal = strategy
            .on_bar(&context, &bar(3, 109.0, 109.0, 101.0, 104.0))
            .expect("expected a long FVG retest");

        assert_eq!(signal.signal.side, SignalSide::Long);
        assert!(signal.signal.rationale.contains("setup=1m"));
        assert!(signal.signal.rationale.contains("confirm=1m"));
    }

    #[test]
    fn waits_for_lower_timeframe_directional_confirmation_before_entry() {
        let mut strategy = FairValueGapStrategy::new(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::StandardRetest,
            setup_timeframe_minutes: 5,
            confirmation_timeframe_minutes: 1,
            entry_window_start_et: NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
            entry_window_end_et: NaiveTime::from_hms_opt(23, 59, 59).unwrap(),
            ..FairValueGapConfig::default()
        });
        let context = strategy_context();
        let source_bars = vec![
            // Setup bar 1.
            bar(0, 100.0, 101.0, 99.0, 100.0),
            bar(1, 100.0, 101.0, 99.0, 100.0),
            bar(2, 100.0, 101.0, 99.0, 100.0),
            bar(3, 100.0, 101.0, 99.0, 100.0),
            bar(4, 100.0, 102.0, 99.0, 101.0),
            // Setup bar 2: bullish displacement.
            bar(5, 101.0, 103.0, 101.0, 102.0),
            bar(6, 102.0, 105.0, 102.0, 104.0),
            bar(7, 104.0, 106.0, 104.0, 105.0),
            bar(8, 105.0, 107.0, 105.0, 106.0),
            bar(9, 106.0, 108.0, 106.0, 107.0),
            // Setup bar 3: keeps the bullish gap open.
            bar(10, 107.0, 109.0, 107.0, 108.0),
            bar(11, 108.0, 110.0, 108.0, 109.0),
            bar(12, 109.0, 111.0, 108.0, 110.0),
            bar(13, 110.0, 111.0, 108.0, 109.0),
            bar(14, 109.0, 110.0, 107.0, 108.0),
            // Lower-timeframe touch with a bearish close should not confirm the long.
            bar(15, 108.0, 108.5, 101.5, 101.8),
            // Next lower-timeframe touch closes back up and should confirm.
            bar(16, 101.8, 105.0, 101.0, 104.8),
        ];

        let mut signal = None;
        for next_bar in source_bars {
            signal = strategy.on_bar(&context, &next_bar);
            if signal.is_some() {
                break;
            }
        }

        let signal = signal.expect("expected a lower-timeframe confirmation signal");
        assert_eq!(signal.signal.side, SignalSide::Long);
        assert!(signal.signal.rationale.contains("setup=5m"));
        assert!(signal.signal.rationale.contains("confirm=1m"));
        assert!(signal.signal.rationale.contains("directional confirmation"));
    }

    #[test]
    fn expires_gap_after_setup_bar_age_limit() {
        let mut strategy = FairValueGapStrategy::new(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::StandardRetest,
            max_gap_age_bars: 1,
            setup_timeframe_minutes: 5,
            confirmation_timeframe_minutes: 1,
            ..FairValueGapConfig::default()
        });
        let context = strategy_context();

        let setup_sequence = vec![
            bar(0, 100.0, 101.0, 99.0, 100.0),
            bar(1, 100.0, 101.0, 99.0, 100.0),
            bar(2, 100.0, 101.0, 99.0, 100.0),
            bar(3, 100.0, 101.0, 99.0, 100.0),
            bar(4, 100.0, 102.0, 99.0, 101.0),
            bar(5, 101.0, 103.0, 101.0, 102.0),
            bar(6, 102.0, 105.0, 102.0, 104.0),
            bar(7, 104.0, 106.0, 104.0, 105.0),
            bar(8, 105.0, 107.0, 105.0, 106.0),
            bar(9, 106.0, 108.0, 106.0, 107.0),
            bar(10, 107.0, 109.0, 107.0, 108.0),
            bar(11, 108.0, 110.0, 108.0, 109.0),
            bar(12, 109.0, 111.0, 108.0, 110.0),
            bar(13, 110.0, 111.0, 108.0, 109.0),
            bar(14, 109.0, 110.0, 107.0, 108.0),
            // One full setup bar later: still no retest.
            bar(15, 108.0, 109.0, 107.0, 108.0),
            bar(16, 108.0, 109.0, 107.0, 108.0),
            bar(17, 108.0, 109.0, 107.0, 108.0),
            bar(18, 108.0, 109.0, 107.0, 108.0),
            bar(19, 108.0, 109.0, 107.0, 108.0),
            // Touch after the gap aged out.
            bar(20, 108.0, 109.0, 101.0, 102.5),
        ];

        for next_bar in setup_sequence {
            assert!(strategy.on_bar(&context, &next_bar).is_none());
        }
    }

    #[test]
    fn blocks_entries_outside_the_configured_new_york_window() {
        let mut strategy = FairValueGapStrategy::new(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::StandardRetest,
            entry_window_start_et: NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
            entry_window_end_et: NaiveTime::from_hms_opt(11, 0, 0).unwrap(),
            ..FairValueGapConfig::default()
        });
        let context = strategy_context();

        assert!(strategy.on_bar(&context, &bar_at(14, 26, 100.0, 102.0, 99.0, 101.0)).is_none());
        assert!(strategy.on_bar(&context, &bar_at(14, 27, 101.0, 107.0, 101.0, 106.0)).is_none());
        assert!(strategy.on_bar(&context, &bar_at(14, 28, 107.0, 110.0, 105.0, 109.0)).is_none());
        assert!(strategy.on_bar(&context, &bar_at(14, 29, 109.0, 109.0, 101.0, 104.0)).is_none());

        let signal = strategy
            .on_bar(&context, &bar_at(14, 30, 104.0, 104.5, 101.0, 103.8))
            .expect("entry should be allowed once the ET window opens");

        assert_eq!(signal.signal.side, SignalSide::Long);
    }

    #[test]
    fn emits_inverse_signal_after_gap_is_invalidated_and_retested() {
        let mut strategy = FairValueGapStrategy::new(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::InverseRetest,
            entry_window_start_et: NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
            entry_window_end_et: NaiveTime::from_hms_opt(23, 59, 59).unwrap(),
            ..FairValueGapConfig::default()
        });
        let context = strategy_context();

        assert!(strategy.on_bar(&context, &bar(0, 100.0, 102.0, 99.0, 101.0)).is_none());
        assert!(strategy.on_bar(&context, &bar(1, 101.0, 107.0, 101.0, 106.0)).is_none());
        assert!(strategy.on_bar(&context, &bar(2, 107.0, 110.0, 105.0, 109.0)).is_none());
        // Normal retests do not fire in inverse mode.
        assert!(strategy.on_bar(&context, &bar(3, 109.0, 104.0, 103.0, 103.8)).is_none());
        // Close through the lower bound to invalidate the bullish gap.
        assert!(strategy.on_bar(&context, &bar(4, 103.8, 104.0, 101.0, 101.5)).is_none());

        let signal = strategy
            .on_bar(&context, &bar(5, 103.9, 104.2, 103.0, 103.2))
            .expect("expected a short IFVG retest after inversion");

        assert_eq!(signal.signal.side, SignalSide::Short);
        assert!(signal.signal.rationale.contains("ifvg_retest"));
        assert!(signal.signal.rationale.contains("original=long"));
    }

    #[test]
    fn enters_after_primary_respect_and_secondary_ifvg_continuation_close() {
        let mut strategy = FairValueGapStrategy::new(FairValueGapConfig {
            entry_model: FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation,
            min_gap_points: 1.0,
            min_displacement_points: 1.0,
            setup_timeframe_minutes: 5,
            confirmation_timeframe_minutes: 1,
            entry_window_start_et: NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
            entry_window_end_et: NaiveTime::from_hms_opt(23, 59, 59).unwrap(),
            ..FairValueGapConfig::default()
        });
        let context = strategy_context();
        let source_bars = vec![
            // Primary setup bar 1.
            bar(0, 100.0, 101.0, 99.0, 100.0),
            bar(1, 100.0, 101.0, 99.0, 100.0),
            bar(2, 100.0, 101.0, 99.0, 100.0),
            bar(3, 100.0, 101.0, 99.0, 100.0),
            bar(4, 100.0, 101.0, 99.0, 100.0),
            // Primary setup bar 2: bullish displacement.
            bar(5, 100.0, 102.0, 100.0, 101.0),
            bar(6, 101.0, 103.0, 101.0, 102.0),
            bar(7, 102.0, 104.0, 102.0, 103.0),
            bar(8, 103.0, 105.0, 103.0, 104.0),
            bar(9, 104.0, 106.0, 104.0, 105.0),
            // Primary setup bar 3: keeps the bullish gap open.
            bar(10, 107.0, 108.0, 107.0, 107.5),
            bar(11, 107.5, 108.5, 107.0, 108.0),
            bar(12, 108.0, 109.0, 107.0, 108.0),
            bar(13, 108.0, 109.0, 107.0, 108.0),
            bar(14, 108.0, 109.0, 107.0, 108.0),
            // Lower-timeframe retest that respects the primary bullish FVG.
            bar(15, 104.0, 106.0, 103.5, 105.5),
            // Secondary 1m structure that forms a bearish FVG inside the respected area.
            bar(16, 105.5, 106.0, 105.0, 105.2),
            bar(17, 105.0, 105.2, 102.0, 102.5),
            bar(18, 102.0, 103.5, 101.5, 103.0),
        ];

        for next_bar in source_bars {
            assert!(
                strategy.on_bar(&context, &next_bar).is_none(),
                "entry should wait for the secondary IFVG continuation close"
            );
        }

        let signal = strategy
            .on_bar(&context, &bar(19, 103.0, 105.6, 102.8, 105.4))
            .expect("expected a long entry once the secondary IFVG closes beyond its edge");

        assert_eq!(signal.signal.side, SignalSide::Long);
        assert!(signal.signal.rationale.contains("primary_respect_secondary_ifvg"));
        assert!(signal.signal.rationale.contains("continuation close beyond edge"));
    }

    fn strategy_context() -> StrategyContext {
        StrategyContext {
            front_month: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 3 },
            },
            current_position: 0,
            risk_snapshot: RiskSnapshot::flat(1, 500.0),
        }
    }

    fn bar(offset_minutes: i64, open: f64, high: f64, low: f64, close: f64) -> Bar {
        let timestamp =
            Utc.with_ymd_and_hms(2026, 1, 6, 9, 30, 0).single().expect("valid timestamp")
                + Duration::minutes(offset_minutes);
        build_bar(timestamp, open, high, low, close)
    }

    fn bar_at(hour: u32, minute: u32, open: f64, high: f64, low: f64, close: f64) -> Bar {
        let timestamp = Utc.with_ymd_and_hms(2026, 1, 6, hour, minute, 0).single().unwrap();
        build_bar(timestamp, open, high, low, close)
    }

    fn build_bar(
        timestamp: chrono::DateTime<chrono::Utc>,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
    ) -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp,
            open,
            high,
            low,
            close,
            volume: 100,
        }
    }
}
