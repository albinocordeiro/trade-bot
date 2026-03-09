use anyhow::Result;
use tradebot_domain::Bar;
use tradebot_engine::{LiveDataRequest, LiveDataSource};

#[derive(Clone, Debug, Default)]
pub struct ReplayLiveDataSource {
    bars: Vec<Bar>,
}

impl ReplayLiveDataSource {
    pub fn new(bars: Vec<Bar>) -> Self {
        Self { bars }
    }
}

impl LiveDataSource for ReplayLiveDataSource {
    fn latest_bars(&self, request: &LiveDataRequest) -> Result<Vec<Bar>> {
        let filtered = self
            .bars
            .iter()
            .filter(|bar| bar.root == request.root && bar.timeframe == request.timeframe)
            .rev()
            .take(request.limit)
            .cloned()
            .collect::<Vec<_>>();

        Ok(filtered.into_iter().rev().collect())
    }
}
