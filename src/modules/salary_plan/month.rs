//! How each part of the plan is doing.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::domain::{Part, Plan};
use crate::shared::types::percent::split_salary;

/// What was spent in a category.
#[derive(Clone, Serialize)]
pub struct Spent {
    pub id: String,
    pub name: String,
    pub total: i64,
    /// The part where it counts.
    #[serde(skip)]
    pub part: Option<String>,
}

/// Money that a pocket received or gave.
pub struct Pocketed {
    pub from: Option<String>,
    pub to: Option<String>,
    pub amount: i64,
}

/// Everything that is recorded in a month.
pub struct Recorded {
    pub plan: Option<Plan>,
    pub income: i64,
    pub pocketed: Vec<Pocketed>,
    /// Highest first.
    pub spent: Vec<Spent>,
}

/// What was spent in the categories of a part, plus the money saved in its pockets.
#[derive(Serialize)]
pub struct Status {
    used: i64,
    pocketed: i64,
    categories: Vec<Spent>,
}

#[derive(Serialize)]
pub struct Going {
    id: String,
    name: String,
    kind: String,
    assigned: i64,
    #[serde(flatten)]
    status: Status,
}

#[derive(Serialize)]
pub struct MonthOfPlan {
    plan: Option<Plan>,
    /// What there is to share out.
    total: i64,
    parts: Vec<Going>,
    unassigned: Status,
}

fn status(spent: &[Spent], part: Option<&str>, net: i64) -> Status {
    // Taking out older savings does not make this month's savings negative.
    let pocketed = net.max(0);
    let own = spent.iter().filter(|one| one.part.as_deref() == part);
    let categories: Vec<_> = own.cloned().collect();
    Status {
        used: pocketed + categories.iter().map(|one| one.total).sum::<i64>(),
        pocketed,
        categories,
    }
}

/// Net money that entered each pocket. Moving it from one to another counts in both.
fn net_of(movements: &[Pocketed]) -> HashMap<&str, i64> {
    let mut net = HashMap::new();
    for Pocketed { from, to, amount } in movements {
        if let Some(from) = from {
            *net.entry(from.as_str()).or_default() -= amount;
        }
        if let Some(to) = to {
            *net.entry(to.as_str()).or_default() += amount;
        }
    }
    net
}

impl MonthOfPlan {
    pub fn new(recorded: Recorded) -> Self {
        let Recorded {
            plan,
            income,
            pocketed,
            spent,
        } = recorded;
        let parts: &[Part] = plan.as_ref().map_or(&[], |plan| &plan.parts);
        let total = plan
            .as_ref()
            .map_or(0, |plan| plan.salary.unwrap_or(income));
        let percents: Vec<_> = parts.iter().map(|part| part.percent).collect();

        // Pockets no part asks for count in the savings part without one, when there is only one.
        let net = net_of(&pocketed);
        let chosen: HashSet<_> = parts
            .iter()
            .filter_map(|part| part.pocket_id.as_deref())
            .collect();
        let rest = net
            .iter()
            .filter(|(pocket, _)| !chosen.contains(*pocket))
            .map(|(_, net)| net)
            .sum();
        let mut open = parts
            .iter()
            .filter(|part| part.pocket_id.is_none() && part.kind == "save");
        let rest_part = match (open.next(), open.next()) {
            (Some(only), None) => Some(only.id.as_str()),
            _ => None,
        };

        let going = parts.iter().zip(split_salary(total, &percents));
        let going = going.map(|(part, assigned)| {
            let own = match part.pocket_id.as_deref() {
                Some(pocket) => net.get(pocket).copied().unwrap_or(0),
                None if rest_part == Some(&part.id) => rest,
                None => 0,
            };
            Going {
                id: part.id.clone(),
                name: part.name.clone(),
                kind: part.kind.clone(),
                assigned,
                status: status(&spent, Some(&part.id), own),
            }
        });
        Self {
            total,
            parts: going.collect(),
            unassigned: status(&spent, None, if rest_part.is_some() { 0 } else { rest }),
            plan,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn part(id: &str, kind: &str, pocket: Option<&str>) -> Part {
        Part {
            id: id.into(),
            name: id.into(),
            percent: 10.0,
            kind: kind.into(),
            category_ids: vec![],
            pocket_id: pocket.map(Into::into),
        }
    }

    fn moved(from: Option<&str>, to: Option<&str>, amount: i64) -> Pocketed {
        Pocketed {
            from: from.map(Into::into),
            to: to.map(Into::into),
            amount,
        }
    }

    /// What each part saved, and at the end what is of none.
    fn saved(parts: Vec<Part>, pocketed: Vec<Pocketed>) -> Vec<Value> {
        let month = MonthOfPlan::new(Recorded {
            plan: Some(Plan {
                salary: Some(1000),
                parts,
            }),
            income: 0,
            pocketed,
            spent: vec![],
        });
        let month = serde_json::to_value(month).unwrap();
        let parts = month["parts"].as_array().unwrap().iter();
        parts
            .chain([&month["unassigned"]])
            .map(|one| one["pocketed"].clone())
            .collect()
    }

    #[test]
    fn nobody_guesses_which_part_a_pocket_is_of() {
        let deposit = || vec![moved(None, Some("viaje"), 50), moved(None, Some("casa"), 7)];
        let casa = || part("a", "save", Some("casa"));
        let open = |id| part(id, "save", None);
        assert_eq!(saved(vec![casa(), open("b")], deposit()), [7, 50, 0]);
        // Two could have it, so it is of none.
        assert_eq!(
            saved(vec![casa(), open("b"), open("c")], deposit()),
            [7, 0, 0, 50]
        );
        let spend = part("b", "spend", None);
        assert_eq!(saved(vec![casa(), spend], deposit()), [7, 0, 50]);
    }

    #[test]
    fn taking_out_older_savings_is_not_saving_less_than_nothing() {
        let parts = || {
            vec![
                part("a", "save", Some("casa")),
                part("b", "save", Some("viaje")),
            ]
        };
        let out = moved(Some("casa"), None, 80);
        let in_ = moved(None, Some("casa"), 30);
        assert_eq!(saved(parts(), vec![out, in_]), [0, 0, 0]);
        // From one to another, it is only saved in the second.
        let across = vec![
            moved(None, Some("casa"), 100),
            moved(Some("casa"), Some("viaje"), 40),
        ];
        assert_eq!(saved(parts(), across), [60, 40, 0]);
    }

    #[test]
    fn without_a_fixed_salary_the_income_is_shared_out() {
        let total = |salary| {
            let month = MonthOfPlan::new(Recorded {
                plan: Some(Plan {
                    salary,
                    parts: vec![part("a", "spend", None)],
                }),
                income: 500,
                pocketed: vec![],
                spent: vec![],
            });
            let month = serde_json::to_value(month).unwrap();
            (
                month["total"].clone(),
                month["parts"][0]["assigned"].clone(),
            )
        };
        assert_eq!(total(Some(1000)), (json!(1000), json!(100)));
        assert_eq!(total(None), (json!(500), json!(50)));
    }
}
