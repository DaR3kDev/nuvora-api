use std::collections::{HashMap, HashSet};

use crate::shared::types::percent::share_of;
use crate::shared::utils::repeat::monthly_days;

/// A pocket with a monthly contribution.
pub struct Scheduled {
    pub id: String,
    pub account_id: String,
    /// For its goal, if it has one.
    pub missing: Option<i64>,
    pub each: i64,
    pub day: i64,
    pub since: String,
}

/// Id, amount and pocket.
pub type Deposit = (String, i64, String);

#[derive(Debug, Default, PartialEq)]
pub struct Due {
    pub deposits: Vec<Deposit>,
    /// The pockets that met their goal.
    pub complete: Vec<String>,
}

impl Due {
    /// `made` are the ids of the contributions already made, and `available` what each account has
    /// outside of its pockets.
    pub fn new(
        pockets: Vec<Scheduled>,
        made: &HashSet<String>,
        mut available: HashMap<String, i64>,
        today: &str,
    ) -> Self {
        let mut due = Self::default();
        for pocket in pockets {
            let (id, mut missing) = (pocket.id, pocket.missing);
            let available = available.entry(pocket.account_id).or_default();
            for day in monthly_days(pocket.day, &pocket.since, today) {
                // Each pocket makes one a month at most.
                let movement = format!("schedule:{id}:{}", &day[..7]);
                if made.contains(&movement) {
                    continue;
                }
                if missing.is_some_and(|missing| missing <= 0) {
                    due.complete.push(id);
                    break;
                }
                let amount = missing.unwrap_or(pocket.each).min(pocket.each);
                // One that the account cannot cover is tried again the next time.
                if amount > *available {
                    continue;
                }
                *available -= amount;
                missing = missing.map(|missing| missing - amount);
                due.deposits.push((movement, amount, id.clone()));
            }
        }
        due
    }

    pub fn is_empty(&self) -> bool {
        self.deposits.is_empty() && self.complete.is_empty()
    }
}

pub struct Income {
    pub id: String,
    pub account_id: String,
    pub amount: i64,
}

/// A pocket that asks for a part of each income.
pub struct Asking {
    pub id: String,
    /// For its goal, if it has one.
    pub missing: Option<i64>,
    pub percent: f64,
}

#[derive(Default)]
struct Account {
    available: i64,
    pockets: Vec<Asking>,
}

/// Id, amount, pocket and income.
pub type Share = (String, i64, String, String);

/// Sends each pocket its share of the incomes of its account. Never goes over the goal of a pocket
/// or the money there was when each income came. Shares are rounded down to whole pesos.
///
/// `available` already has the incomes in it. `revisions` are the times each one was shared out:
/// they make the ids unique.
pub fn shares_of(
    incomes: &[Income],
    available: HashMap<String, i64>,
    pockets: Vec<(String, Asking)>,
    revisions: &HashMap<String, i64>,
) -> Vec<Share> {
    let mut accounts: HashMap<String, Account> = HashMap::new();
    for (id, available) in available {
        accounts.entry(id).or_default().available = available;
    }
    for (account, pocket) in pockets {
        accounts.entry(account).or_default().pockets.push(pocket);
    }
    // An income cannot fill a pocket with the money of the ones that came after it.
    for income in incomes {
        if let Some(account) = accounts.get_mut(&income.account_id) {
            account.available -= income.amount;
        }
    }
    let mut shares = vec![];
    for income in incomes {
        let Some(account) = accounts.get_mut(&income.account_id) else {
            continue;
        };
        account.available += income.amount;
        let revision = revisions.get(&income.id).unwrap_or(&0);
        for pocket in &mut account.pockets {
            let share = share_of(income.amount, pocket.percent);
            let amount = share
                .min(pocket.missing.unwrap_or(share))
                .min(account.available);
            if amount <= 0 {
                continue;
            }
            account.available -= amount;
            pocket.missing = pocket.missing.map(|missing| missing - amount);
            let id = format!("income:{}:{}:{revision}", income.id, pocket.id);
            shares.push((id, amount, pocket.id.clone(), income.id.clone()));
        }
    }
    shares
}

/// What a pocket has, and what an income put in it.
pub struct Given {
    pub pocket_id: String,
    pub balance: i64,
    pub given: i64,
}

impl Given {
    /// If the pocket no longer has the money, what is left.
    pub fn to_take(&self) -> i64 {
        self.balance.min(self.given).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contributions_stop_at_the_goal_and_at_what_the_account_has() {
        let due = |missing, available| {
            let pocket = Scheduled {
                id: "p".into(),
                account_id: "a".into(),
                missing,
                each: 100,
                day: 5,
                since: "2026-01-01".into(),
            };
            let available = HashMap::from([("a".into(), available)]);
            Due::new(vec![pocket], &HashSet::new(), available, "2026-03-31")
        };
        let amounts = |due: Due| due.deposits.iter().map(|one| one.1).collect::<Vec<_>>();
        assert_eq!(amounts(due(None, 1000)), [100, 100, 100]);
        assert_eq!(amounts(due(None, 250)), [100, 100]);
        let met = due(Some(150), 1000);
        assert_eq!(met.complete, ["p"]);
        assert_eq!(amounts(met), [100, 50]);
    }

    #[test]
    fn an_income_is_not_shared_out_beyond_what_there_is() {
        let shares = |available, missing| {
            let incomes = [Income {
                id: "i".into(),
                account_id: "a".into(),
                amount: 1001,
            }];
            let pocket = Asking {
                id: "p".into(),
                missing,
                percent: 50.0,
            };
            let available = HashMap::from([("a".into(), available)]);
            let shares = shares_of(
                &incomes,
                available,
                vec![("a".into(), pocket)],
                &HashMap::new(),
            );
            shares.first().map(|one| one.1)
        };
        assert_eq!(shares(1001, None), Some(500));
        assert_eq!(shares(300, None), Some(300));
        assert_eq!(shares(-5, None), None);
        assert_eq!(shares(1001, Some(20)), Some(20));
        assert_eq!(shares(1001, Some(0)), None);
    }

    #[test]
    fn taking_back_an_income_never_leaves_a_pocket_below_zero() {
        let take = |balance, given| {
            let pocket_id = String::new();
            Given {
                pocket_id,
                balance,
                given,
            }
            .to_take()
        };
        assert_eq!((take(100, 60), take(40, 60), take(0, 60)), (60, 40, 0));
    }
}
