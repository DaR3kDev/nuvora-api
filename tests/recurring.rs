//! Movements that repeat. Today is the 29 of December of 2025.

mod common;

use common::*;
use serde_json::{Value as Json, json};

const TODAY: &str = "2025-12-29";

fn rule(user: &User, number: u8, category: &str, amount: i64, account: &str) -> Json {
    let mut body = user.movement(number, account, category, amount);
    body["date"] = json!(TODAY);
    body["frequency"] = json!("weekly");
    body["active"] = json!(true);
    body
}

/// As if the app had not been opened since then.
fn backdate(server: &Server, day: &str) {
    let sql = "UPDATE recurring_transactions SET start_date = ?1, next_date = ?1";
    server.db.0.borrow().execute(sql, [day]).unwrap();
}

fn run(user: &User) -> i64 {
    let (status, answer) = user.ask("POST", "pocket-schedule", json!({}));
    assert_eq!(status, 200, "{answer}");
    answer["made"].as_i64().unwrap()
}

#[test]
fn records_what_is_due_once() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 100);
    let body = rule(&ana, 10, "Vivienda", 10, &bank);
    ana.ok("POST", "recurring", body.clone());
    // It moved on, and it is still the same one.
    ana.ok("POST", "recurring", body);
    assert_eq!(ana.money(&bank).0, 90);
    let path = format!("recurring/{}", id(10));
    let saved = ana.get(&path);
    assert_eq!(
        (&saved["date"], &saved["startDate"]),
        (&json!("2026-01-05"), &json!(TODAY))
    );

    // Three weeks away: the one of today was already recorded.
    backdate(&server, "2025-12-08");
    assert_eq!(run(&ana), 3);
    assert_eq!(run(&ana), 0);
    assert_eq!(ana.money(&bank).0, 60);
    assert_eq!(ana.get(&path)["date"], "2026-01-05");
    // Deleting one of them does not bring it back.
    ana.ok(
        "DELETE",
        &format!("transactions/{}_{TODAY}", id(10)),
        Json::Null,
    );
    assert_eq!(run(&ana), 0);
    assert_eq!(ana.money(&bank).0, 70);
    // What it recorded stays.
    ana.ok("DELETE", &path, Json::Null);
    assert_eq!(ana.money(&bank).0, 70);
    assert_eq!(
        ana.no("GET", &path, Json::Null),
        (404, "Ese movimiento ya no existe.".into())
    );
}

#[test]
fn a_paused_one_does_not_catch_up() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 100);
    let mut body = rule(&ana, 10, "Vivienda", 10, &bank);
    body["active"] = json!(false);
    ana.ok("POST", "recurring", body.clone());
    backdate(&server, "2025-12-19");
    assert_eq!(run(&ana), 0);
    body["active"] = json!(true);
    body["date"] = json!("2025-12-19");
    let path = format!("recurring/{}", id(10));
    ana.ok("PUT", &path, body);
    assert_eq!(ana.money(&bank).0, 100);
    assert_eq!(ana.get(&path)["date"], "2026-01-02");
}

#[test]
fn shares_each_income_among_the_pockets() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    // In debt: the first income only pays it back.
    let bank = ana.account(1, "Banco", -1000);
    let pocket = |number: u8, percent: i64, goal: Json| {
        json!({ "id": id(number), "name": format!("p{number}"), "description": "", "accountId": bank, "goalAmount": goal,
            "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": percent })
    };
    ana.ok("POST", "pockets", pocket(20, 10, Json::Null));
    ana.ok("POST", "pockets", pocket(21, 50, json!(700)));
    let mut future = rule(&ana, 10, "Salario", 1000, &bank);
    future["date"] = json!("2026-01-05");
    ana.ok("POST", "recurring", future);
    backdate(&server, "2025-12-08");
    assert_eq!(run(&ana), 4);
    let balance = |number: u8| ana.get(&format!("pockets/{}", id(number)))["balance"].clone();
    // Three shares of 100, and 500 and 200 up to the goal.
    assert_eq!((balance(20), balance(21)), (json!(300), json!(700)));
    assert_eq!(ana.money(&bank), (3000, 1000));
    // From the newest, although all were recorded at once.
    let history = ana.get(&format!("pockets/{}/movements", id(20)));
    assert_eq!(
        history[0]["id"],
        format!("income:{}_{TODAY}:{}:0", id(10), id(20))
    );
    // Each share belongs to its income.
    ana.ok(
        "DELETE",
        &format!("transactions/{}_2025-12-15", id(10)),
        Json::Null,
    );
    assert_eq!((balance(20), balance(21)), (json!(200), json!(200)));
}

#[test]
fn a_year_away_is_recorded_at_once() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    ana.ok("POST", "recurring", rule(&ana, 10, "Salario", 1000, &bank));
    ana.ok("POST", "recurring", rule(&ana, 11, "Mercado", 1, &bank));
    backdate(&server, "2024-12-30");
    // The one of today was already recorded.
    assert_eq!(run(&ana), 52 * 2);
    assert_eq!(ana.money(&bank).0, 53 * 999);
}

#[test]
fn the_contributions_come_after_the_incomes() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    ana.ok("POST", "recurring", rule(&ana, 10, "Salario", 1000, &bank));
    let pocket = json!({ "id": id(20), "name": "Viaje", "description": "", "accountId": bank, "goalAmount": null,
        "deadline": null, "autoAmount": 1500, "autoDay": 1, "incomePercent": 0 });
    ana.ok("POST", "pockets", pocket);
    let sql = "UPDATE pockets SET auto_since = '2025-12-01'; UPDATE recurring_transactions SET start_date = '2025-12-22', next_date = '2025-12-22'";
    server.db.0.borrow().execute_batch(sql).unwrap();
    assert_eq!(run(&ana), 2);
    assert_eq!(ana.money(&bank), (2000, 1500));
}

#[test]
fn says_what_is_wrong_with_a_rule() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    for (field, value, expected) in [
        ("frequency", json!("daily"), "Elige cada cuánto se repite."),
        ("active", Json::Null, "Elige sí o no."),
        (
            "date",
            json!("2025-12-27"),
            "Elige una fecha desde hoy en adelante.",
        ),
        ("accountId", json!("nada"), "Elige una de tus cuentas."),
        (
            "type",
            json!("income"),
            "Elige una categoría del mismo tipo que el movimiento.",
        ),
    ] {
        let mut body = rule(&ana, 10, "Vivienda", 10, &bank);
        body[field] = value;
        assert_eq!(ana.no("POST", "recurring", body), (400, expected.into()));
    }
    // It protects its account and its category.
    let mut future = rule(&ana, 10, "Vivienda", 10, &bank);
    future["date"] = json!("2026-01-31");
    ana.ok("POST", "recurring", future.clone());
    assert_eq!(
        ana.no("DELETE", &format!("accounts/{bank}"), Json::Null).0,
        409
    );
    assert_eq!(
        ana.no(
            "DELETE",
            &format!("categories/{}", ana.category("Vivienda")),
            Json::Null
        )
        .0,
        409
    );
    let status = format!("accounts/{bank}/status");
    let archive = json!({ "archived": true });
    assert_eq!(
        ana.no("PUT", &status, archive.clone()).1,
        "Primero pausa los movimientos que se repiten en ella."
    );
    // Paused in an archived account, it can be corrected but not used.
    let path = format!("recurring/{}", id(10));
    future["active"] = json!(false);
    ana.ok("PUT", &path, future.clone());
    ana.ok("PUT", &status, archive);
    future["amount"] = json!(20);
    ana.ok("PUT", &path, future.clone());
    future["active"] = json!(true);
    assert_eq!(ana.no("PUT", &path, future).0, 409);
}

#[test]
fn nobody_touches_the_rules_of_another() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    let bank = ana.account(1, "Banco", 0);
    ana.ok("POST", "recurring", rule(&ana, 10, "Vivienda", 10, &bank));
    backdate(&server, "2025-12-15");
    let own = luis.account(2, "Banco de Luis", 0);
    let path = format!("recurring/{}", id(10));
    for (method, path) in [
        ("GET", path.as_str()),
        ("PUT", &path),
        ("DELETE", &path),
        ("POST", "recurring"),
    ] {
        let body = rule(&luis, 10, "Vivienda", 10, &own);
        assert_eq!(luis.no(method, path, body).0, 404, "{method}");
    }
    // What is due for one is not recorded by the other.
    assert_eq!(run(&luis), 0);
    assert_eq!(ana.money(&bank).0, -10);
    assert_eq!(run(&ana), 2);
}
