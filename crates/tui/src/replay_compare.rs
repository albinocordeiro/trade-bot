use tradebot_domain::SignalSide;

use crate::strategy_form::ReplayStrategyConfig;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplaySignalMarker {
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub side: SignalSide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayCompareOverlay {
    pub base_label: String,
    pub candidate_label: String,
    pub base_config: ReplayStrategyConfig,
    pub candidate_config: ReplayStrategyConfig,
    pub base_signals: Vec<ReplaySignalMarker>,
    pub candidate_signals: Vec<ReplaySignalMarker>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReplayCompareRequest {
    pub(crate) base_label: String,
    pub(crate) candidate_label: String,
    pub(crate) base_config: ReplayStrategyConfig,
    pub(crate) candidate_config: ReplayStrategyConfig,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ReplayCompareState {
    enabled: bool,
    request: Option<ReplayCompareRequest>,
    overlay: Option<ReplayCompareOverlay>,
}

impl ReplayCompareState {
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled && self.overlay.is_some()
    }

    pub(crate) fn is_available(&self) -> bool {
        self.request.is_some()
    }

    pub(crate) fn overlay(&self) -> Option<&ReplayCompareOverlay> {
        self.overlay.as_ref()
    }

    pub(crate) fn request(&self) -> Option<&ReplayCompareRequest> {
        self.request.as_ref()
    }

    pub(crate) fn active_overlay(&self) -> Option<&ReplayCompareOverlay> {
        if self.is_enabled() { self.overlay.as_ref() } else { None }
    }

    pub(crate) fn configure(
        &mut self,
        base_label: impl Into<String>,
        candidate_label: impl Into<String>,
        base_config: ReplayStrategyConfig,
        candidate_config: ReplayStrategyConfig,
    ) {
        self.enabled = false;
        self.overlay = None;
        self.request = Some(ReplayCompareRequest {
            base_label: base_label.into(),
            candidate_label: candidate_label.into(),
            base_config,
            candidate_config,
        });
    }

    pub(crate) fn set_overlay(&mut self, overlay: ReplayCompareOverlay) {
        self.request = Some(ReplayCompareRequest {
            base_label: overlay.base_label.clone(),
            candidate_label: overlay.candidate_label.clone(),
            base_config: overlay.base_config,
            candidate_config: overlay.candidate_config,
        });
        self.overlay = Some(overlay);
        self.enabled = true;
    }

    pub(crate) fn invalidate_overlay(&mut self) {
        self.enabled = false;
        self.overlay = None;
    }

    pub(crate) fn clear(&mut self) {
        self.enabled = false;
        self.request = None;
        self.overlay = None;
    }

    pub(crate) fn toggle(&mut self) {
        if self.overlay.is_some() {
            self.enabled = !self.enabled;
        }
    }
}
