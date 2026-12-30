//! Many operations at random, right and wrong. After each one, the money is added up again here from
//! what the lists show, without the queries of the server.

use std::collections::HashMap;

use nuvora_api::database::{Statement, Value};
use serde_json::{Value as Json, json};

use crate::common::{DAY, Server, User, execute};

/// The same numbers for the same seed, so that a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, max: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % max
    }

    fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len() as u64) as usize]
    }

    fn id(&mut self, kind: u32, count: u64) -> String {
        id(kind, self.below(count))
    }
}

fn id(kind: u32, number: u64) -> String {
    format!("{kind:08x}-0000-4000-8000-{number:012x}")
}

const ACCOUNT: u32 = 1;
const POCKET: u32 = 2;
const MOVEMENT: u32 = 3;
const TRANSFER: u32 = 4;
const DEBT: u32 = 5;
const PAYMENT: u32 = 6;
const RULE: u32 = 7;
const DEPOSIT: u32 = 8;

fn number(value: &Json) -> i64 {
    value.as_i64().unwrap_or_else(|| panic!("{value}"))
}

fn rows(server: &Server, sql: &str) -> Vec<Vec<Value>> {
    let statement = Statement {
        sql: sql.to_owned().into(),
        values: vec![],
    };
    let rows = execute(&server.db.0.borrow(), statement).unwrap();
    rows.into_iter().map(|row| row.0).collect()
}

/// Everything about money that is saved.
fn saved(server: &Server) -> Vec<Vec<Vec<Value>>> {
    let tables = [
        "accounts",
        "transactions",
        "transfers",
        "pockets",
        "pocket_movements",
        "debts",
        "debt_payments",
        "recurring_transactions",
    ];
    let all = |table| rows(server, &format!("SELECT * FROM {table} ORDER BY id"));
    tables.into_iter().map(all).collect()
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn whole(value: &Value) -> i64 {
    match value {
        Value::Integer(number) => *number,
        other => panic!("{other:?}"),
    }
}

/// Adds up each movement by hand.
fn check(user: &User, place: &str) {
    let server = user.server;
    let mut money: HashMap<String, i64> = HashMap::new();
    let mut add = |account: &Value, amount: i64| {
        if let Some(account) = text(account) {
            *money.entry(account).or_default() += amount;
        }
    };
    for row in rows(server, "SELECT id, initial_balance FROM accounts") {
        add(&row[0], whole(&row[1]));
    }
    for row in rows(server, "SELECT account_id, type, amount FROM transactions") {
        let is_income = text(&row[1]).unwrap() == "income";
        add(
            &row[0],
            if is_income {
                whole(&row[2])
            } else {
                -whole(&row[2])
            },
        );
    }
    for row in rows(
        server,
        "SELECT from_account_id, to_account_id, amount FROM transfers",
    ) {
        add(&row[0], -whole(&row[2]));
        add(&row[1], whole(&row[2]));
    }
    // What is borrowed comes in, and what is given back goes out. What is lent, the other way.
    let sign = |kind: &Value| if text(kind).unwrap() == "owe" { 1 } else { -1 };
    for row in rows(server, "SELECT account_id, kind, amount FROM debts") {
        add(&row[0], sign(&row[1]) * whole(&row[2]));
    }
    for row in rows(
        server,
        "SELECT p.account_id, d.kind, p.amount FROM debt_payments p JOIN debts d ON d.id = p.debt_id",
    ) {
        add(&row[0], -sign(&row[1]) * whole(&row[2]));
    }
    let mut held: HashMap<String, i64> = HashMap::new();
    for row in rows(
        server,
        "SELECT from_pocket_id, to_pocket_id, amount FROM pocket_movements",
    ) {
        for (pocket, amount) in [(&row[0], -whole(&row[2])), (&row[1], whole(&row[2]))] {
            if let Some(pocket) = text(pocket) {
                *held.entry(pocket).or_default() += amount;
            }
        }
    }

    let mut reserved: HashMap<String, i64> = HashMap::new();
    for pocket in user.get("pockets").as_array().unwrap() {
        let balance = number(&pocket["balance"]);
        let expected = held.get(pocket["id"].as_str().unwrap()).unwrap_or(&0);
        assert_eq!(balance, *expected, "{place} {pocket}");
        assert!(balance >= 0, "{place} {pocket}");
        if pocket["status"] == "archived" {
            assert_eq!(balance, 0, "{place} {pocket}");
        }
        let account = pocket["accountId"].as_str().unwrap().to_owned();
        *reserved.entry(account).or_default() += balance;
    }
    let mut total = 0;
    let accounts = user.get("accounts");
    for account in accounts.as_array().unwrap() {
        let id = account["id"].as_str().unwrap();
        assert_eq!(number(&account["balance"]), money[id], "{place} {account}");
        let expected = reserved.get(id).unwrap_or(&0);
        assert_eq!(number(&account["reserved"]), *expected, "{place} {account}");
        total += money[id];
    }
    let summary = user.get("summary?month=2025-12");
    assert_eq!(number(&summary["balance"]), total, "{place} {summary}");
    let all_reserved: i64 = reserved.values().sum();
    assert_eq!(number(&summary["reserved"]), all_reserved, "{place}");
    for debt in user.get("debts").as_array().unwrap() {
        let paid: i64 = debt["payments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| number(&one["amount"]))
            .sum();
        assert_eq!(number(&debt["paid"]), paid, "{place} {debt}");
        assert!(paid <= number(&debt["amount"]), "{place} {debt}");
    }
}

/// Something that a person could do, and sometimes what they could not.
fn next(random: &mut Random, categories: &[(String, String)]) -> (&'static str, String, Json) {
    let account = random.id(ACCOUNT, 4);
    let pocket = random.id(POCKET, 4);
    let amount = (random.below(60) + 1) * 1000;
    let date = format!("2025-12-{:02}", random.below(28) + 1);
    let (category, kind) = &categories[random.below(categories.len() as u64) as usize];
    let is_new = random.below(3) != 0;
    // The same body creates one or changes it.
    let save = |path: &str, id: &str, body: Json| {
        if is_new {
            ("POST", path.to_owned(), body)
        } else {
            ("PUT", format!("{path}/{id}"), body)
        }
    };
    match random.below(20) {
        0..=4 => {
            let id = random.id(MOVEMENT, 12);
            let body = json!({ "id": id, "type": kind, "amount": amount, "accountId": account,
                "categoryId": category, "date": date, "note": "" });
            save("transactions", &id, body)
        }
        5 => (
            "DELETE",
            format!("transactions/{}", random.id(MOVEMENT, 12)),
            Json::Null,
        ),
        6 | 7 => {
            let id = random.id(TRANSFER, 8);
            let body = json!({ "id": id, "amount": amount, "fromAccountId": account,
                "toAccountId": random.id(ACCOUNT, 4), "date": date, "note": "" });
            save("transfers", &id, body)
        }
        8 => (
            "DELETE",
            format!("transfers/{}", random.id(TRANSFER, 8)),
            Json::Null,
        ),
        9 | 10 => {
            let r#type = random.one(&["deposit", "withdrawal", "transfer"]);
            let body = json!({ "id": random.id(DEPOSIT, 40), "type": r#type, "amount": amount,
                "fromPocketId": pocket, "toPocketId": random.id(POCKET, 4), "note": "" });
            ("POST", "pocket-movements".into(), body)
        }
        11 => {
            let status = random.one(&["active", "active", "paused", "completed", "archived"]);
            let path = format!("pockets/{pocket}/status");
            ("PUT", path, json!({ "status": status }))
        }
        12 => {
            let id = random.id(DEBT, 4);
            let account = (random.below(3) != 0).then_some(account);
            let body = json!({ "id": id, "kind": random.one(&["owe", "lent"]), "person": "Eva",
                "amount": amount, "accountId": account, "date": date, "dueDate": null, "note": "" });
            save("debts", &id, body)
        }
        13 => (
            "DELETE",
            format!("debts/{}", random.id(DEBT, 4)),
            Json::Null,
        ),
        14 | 15 => {
            let id = random.id(PAYMENT, 8);
            let path = format!("debts/{}/payments", random.id(DEBT, 4));
            let body =
                json!({ "id": id, "amount": amount / 2, "accountId": account, "date": date });
            save(&path, &id, body)
        }
        16 => {
            let id = random.id(RULE, 3);
            let body = json!({ "id": id, "type": kind, "amount": amount, "accountId": account,
                "categoryId": category, "date": "2026-02-01", "note": "", "frequency": "weekly",
                "active": random.below(4) != 0 });
            save("recurring", &id, body)
        }
        17 => {
            let row = |copy: u64| {
                json!({ "type": kind, "amount": amount, "accountId": account,
                "categoryId": category, "date": date, "note": "", "copy": copy })
            };
            ("POST", "import".into(), json!({ "rows": [row(0), row(1)] }))
        }
        18 => {
            let archived = random.below(2) == 0;
            let path = format!("accounts/{account}/status");
            ("PUT", path, json!({ "archived": archived }))
        }
        _ => ("POST", "pocket-schedule".into(), Json::Null),
    }
}

fn play(seed: u64) -> (usize, usize) {
    let server = Server::new();
    let user = User::new(&server, "ana");
    let mut random = Random(seed * 7919 + 13);
    for number in 0..4 {
        let account = json!({ "id": id(ACCOUNT, number), "name": format!("C{number}"),
            "type": "bank", "initialBalance": 100_000 * number });
        user.ok("POST", "accounts", account);
        // One with a goal, two that are filled each month and all with a part of the incomes.
        let auto = (number < 2).then_some(4000);
        let pocket = json!({ "id": id(POCKET, number), "name": format!("P{number}"),
            "description": "", "accountId": id(ACCOUNT, number % 3), "deadline": null,
            "goalAmount": (number == 1).then_some(30_000), "autoAmount": auto,
            "autoDay": auto.map(|_| 5), "incomePercent": 33.33 });
        user.ok("POST", "pockets", pocket);
    }
    let categories: Vec<(String, String)> = user
        .get("categories")
        .as_array()
        .unwrap()
        .iter()
        .map(|one| {
            let text = |key: &str| one[key].as_str().unwrap().to_owned();
            (text("id"), text("type"))
        })
        .collect();
    let (mut done, mut refused) = (0, 0);
    for step in 0..120 {
        if random.below(8) == 0 {
            let days = 1 + random.below(6) as i64;
            server.now.set(server.now.get() + days * DAY);
            // Using it keeps the session open.
            server.session(&user.cookie);
        }
        let (method, path, body) = next(&mut random, &categories);
        let place = format!("{seed}.{step} {method} {path} {body}");
        let before = saved(&server);
        let (status, answer) = user.ask(method, &path, body.clone());
        assert!(status < 500, "{place} {answer}");
        if status == 200 {
            done += 1;
            // The phone did not get the answer and sends it again.
            if method == "POST" && path != "pocket-schedule" {
                let once = saved(&server);
                assert_eq!(user.ask(method, &path, body).0, 200, "{place}");
                assert_eq!(saved(&server), once, "{place}");
            }
        } else {
            refused += 1;
            assert_eq!(saved(&server), before, "{place} {answer}");
        }
        check(&user, &place);
    }
    (done, refused)
}

#[test]
fn the_money_always_adds_up() {
    // To try others: SEEDS=1000 cargo test the_money_always_adds_up
    let from = std::env::var("SEEDS").map_or(1, |text| text.parse().unwrap());
    let results: Vec<_> = (from..from + 12).map(play).collect();
    let done: usize = results.iter().map(|one| one.0).sum();
    let refused: usize = results.iter().map(|one| one.1).sum();
    // Neither all right nor all wrong would prove much.
    assert!(done > 400 && refused > 200, "{done} {refused}");
}
