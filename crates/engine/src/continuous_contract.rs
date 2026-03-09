use chrono::{DateTime, Datelike, Days, NaiveDate, Utc, Weekday};
use tradebot_domain::{ContractChain, ContractId, ContractMonth, ContractRoot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RollBoundary {
    pub current_contract: ContractId,
    pub next_contract: ContractId,
    pub roll_date: NaiveDate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuarterlyRollPolicy {
    roll_days_before_expiry: u64,
}

impl QuarterlyRollPolicy {
    pub fn new(roll_days_before_expiry: u64) -> Self {
        Self { roll_days_before_expiry }
    }

    pub fn contract_chain_for(
        &self,
        root: ContractRoot,
        timestamp: DateTime<Utc>,
    ) -> ContractChain {
        let front_month = self.front_month_for(root, timestamp);
        let next_month = self.next_quarter(front_month.month);

        ContractChain { root, front_month, next_month: ContractId { root, month: next_month } }
    }

    pub fn front_month_for(&self, root: ContractRoot, timestamp: DateTime<Utc>) -> ContractId {
        let boundary = self.roll_boundary(root, timestamp.date_naive());
        if timestamp.date_naive() >= boundary.roll_date {
            boundary.next_contract
        } else {
            boundary.current_contract
        }
    }

    pub fn roll_boundary(&self, root: ContractRoot, date: NaiveDate) -> RollBoundary {
        let current_month = self.current_quarter_month(date);
        let current_contract = ContractId { root, month: current_month };
        let next_contract = ContractId { root, month: self.next_quarter(current_month) };

        let expiry = third_friday(current_month.year, current_month.month);
        let roll_date =
            expiry.checked_sub_days(Days::new(self.roll_days_before_expiry)).unwrap_or(expiry);

        RollBoundary { current_contract, next_contract, roll_date }
    }

    fn current_quarter_month(&self, date: NaiveDate) -> ContractMonth {
        let quarter_month = match date.month() {
            1..=3 => 3,
            4..=6 => 6,
            7..=9 => 9,
            _ => 12,
        };

        ContractMonth { year: date.year(), month: quarter_month }
    }

    fn next_quarter(&self, month: ContractMonth) -> ContractMonth {
        match month.month {
            3 => ContractMonth { year: month.year, month: 6 },
            6 => ContractMonth { year: month.year, month: 9 },
            9 => ContractMonth { year: month.year, month: 12 },
            _ => ContractMonth { year: month.year + 1, month: 3 },
        }
    }
}

fn third_friday(year: i32, month: u32) -> NaiveDate {
    let mut date = NaiveDate::from_ymd_opt(year, month, 1).expect("valid quarter month");
    let mut fridays_seen = 0;

    loop {
        if date.weekday() == Weekday::Fri {
            fridays_seen += 1;
            if fridays_seen == 3 {
                return date;
            }
        }

        date = date.checked_add_days(Days::new(1)).expect("third Friday should exist");
    }
}

#[cfg(test)]
mod tests {
    use super::QuarterlyRollPolicy;
    use chrono::{TimeZone, Utc};
    use tradebot_domain::ContractRoot;

    #[test]
    fn rolls_before_expiry_boundary() {
        let policy = QuarterlyRollPolicy::new(8);

        let before_roll = Utc.with_ymd_and_hms(2026, 3, 11, 14, 0, 0).unwrap();
        let after_roll = Utc.with_ymd_and_hms(2026, 3, 12, 14, 0, 0).unwrap();

        let before = policy.front_month_for(ContractRoot::Mes, before_roll);
        let after = policy.front_month_for(ContractRoot::Mes, after_roll);

        assert_eq!(before.to_string(), "MESH26");
        assert_eq!(after.to_string(), "MESM26");
    }
}
