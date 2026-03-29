use serde::{Deserialize, Serialize};
use tradebot_domain::SignalSide;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TradeManagementConfig {
    pub stop_loss_points: f64,
    pub reward_multiple: f64,
}

impl TradeManagementConfig {
    pub fn reward_multiple(self) -> f64 {
        self.reward_multiple.max(0.0)
    }

    pub fn take_profit_points(self) -> f64 {
        if self.stop_loss_points <= f64::EPSILON {
            0.0
        } else {
            (self.stop_loss_points.max(0.0) * self.reward_multiple()).max(0.0)
        }
    }

    pub fn exit_levels(self, entry_reference: f64, side: SignalSide) -> (Option<f64>, Option<f64>) {
        let stop_loss = if self.stop_loss_points > 0.0 {
            Some(match side {
                SignalSide::Long => entry_reference - self.stop_loss_points,
                SignalSide::Short => entry_reference + self.stop_loss_points,
            })
        } else {
            None
        };

        let take_profit_points = self.take_profit_points();
        let take_profit = if take_profit_points > 0.0 {
            Some(match side {
                SignalSide::Long => entry_reference + take_profit_points,
                SignalSide::Short => entry_reference - take_profit_points,
            })
        } else {
            None
        };

        (stop_loss, take_profit)
    }
}

impl Default for TradeManagementConfig {
    fn default() -> Self {
        Self { stop_loss_points: 8.0, reward_multiple: 1.5 }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
struct RawTradeManagementConfig {
    stop_loss_points: Option<f64>,
    reward_multiple: Option<f64>,
    take_profit_points: Option<f64>,
}

impl<'de> Deserialize<'de> for TradeManagementConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawTradeManagementConfig::deserialize(deserializer)?;
        let defaults = Self::default();
        let stop_loss_points = raw.stop_loss_points.unwrap_or(defaults.stop_loss_points).max(0.0);
        let reward_multiple = match (raw.reward_multiple, raw.take_profit_points) {
            (Some(reward_multiple), _) => reward_multiple.max(0.0),
            (None, Some(take_profit_points)) if stop_loss_points > f64::EPSILON => {
                (take_profit_points.max(0.0) / stop_loss_points).max(0.0)
            }
            _ => defaults.reward_multiple,
        };

        Ok(Self { stop_loss_points, reward_multiple })
    }
}

#[cfg(test)]
mod tests {
    use super::TradeManagementConfig;

    #[test]
    fn derives_reward_multiple_from_legacy_take_profit_points() {
        let config: TradeManagementConfig =
            serde_json::from_str(r#"{"stop_loss_points":8.0,"take_profit_points":12.0}"#)
                .expect("legacy trade management config should deserialize");

        assert_eq!(config.stop_loss_points, 8.0);
        assert_eq!(config.reward_multiple, 1.5);
        assert_eq!(config.take_profit_points(), 12.0);
    }

    #[test]
    fn serializes_reward_multiple_instead_of_take_profit_points() {
        let json = serde_json::to_string(&TradeManagementConfig::default())
            .expect("trade management config should serialize");

        assert!(json.contains("reward_multiple"));
        assert!(!json.contains("take_profit_points"));
    }
}
