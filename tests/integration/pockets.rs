//! Pockets, their movements and their monthly contributions. Today is the 29 of December of 2025.

use crate::common::*;
use serde_json::{Value as Json, json};

fn pocket(number: u8, account: &str) -> Json {
    json!({
        "id": id(number), "name": format!("Cajita {number}"), "description": "", "accountId": account,
        "goalAmount": null, "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": 0
    })
}

fn with(mut body: Json, changes: &[(&str, Json)]) -> Json {
    for (key, value) in changes {
        body[key] = value.clone();
    }
    body
}

fn balance(user: &User, number: u8) -> i64 {
    user.get(&format!("pockets/{}", id(number)))["balance"]
        .as_i64()
        .unwrap()
}

fn deposit(number: u8, pocket: u8, amount: i64) -> Json {
    json!({ "id": id(number), "type": "deposit", "toPocketId": id(pocket), "amount": amount, "note": "" })
}

/// As if it had been saving since that day.
fn since(server: &Server, day: &str) {
    server
        .db
        .0
        .borrow()
        .execute("UPDATE pockets SET auto_since = ?1", [day])
        .unwrap();
}

fn run(user: &User) -> i64 {
    let (status, answer) = user.ask("POST", "pocket-schedule", json!({}));
    assert_eq!(status, 200, "{answer}");
    answer["made"].as_i64().unwrap()
}

#[test]
fn a_pocket_is_saved_once() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let body = with(
        pocket(10, &bank),
        &[
            ("incomePercent", json!(33.33)),
            ("deadline", json!("2026-12-31")),
        ],
    );
    ana.ok("POST", "pockets", body.clone());
    ana.ok("POST", "pockets", body.clone());
    assert_eq!(
        ana.no(
            "POST",
            "pockets",
            with(body.clone(), &[("name", json!("Otra"))])
        )
        .0,
        409
    );
    let mut expected = with(
        body,
        &[
            ("status", json!("active")),
            ("accountName", json!("Banco")),
            ("balance", json!(0)),
        ],
    );
    assert_eq!(ana.get(&format!("pockets/{}", id(10))), expected);
    // Whole percentages compare the same as they are sent.
    expected = with(pocket(11, &bank), &[("incomePercent", json!(50.0))]);
    ana.ok("POST", "pockets", expected.clone());
    ana.ok("POST", "pockets", expected);
    assert_eq!(ana.get("pockets").as_array().unwrap().len(), 2);
}

#[test]
fn says_what_is_wrong_with_a_pocket() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let percent = "Escribe un porcentaje entre 0 y 100, con máximo dos decimales.";
    for (field, value, expected) in [
        ("name", json!(""), "Escribe un nombre para la cajita."),
        (
            "description",
            json!("a".repeat(201)),
            "La descripción admite máximo 200 caracteres.",
        ),
        ("accountId", Json::Null, "Elige una cuenta."),
        ("goalAmount", json!(0), "Escribe un valor mayor que cero."),
        (
            "deadline",
            json!("mañana"),
            "Escribe la fecha como AAAA-MM-DD, por ejemplo 2026-12-31.",
        ),
        ("autoDay", json!(29), "Escribe un día entre 1 y 28."),
        ("autoDay", json!(5), "Escribe cuánto se aporta cada mes."),
        (
            "autoAmount",
            json!(5),
            "Elige qué día del mes se hace el aporte.",
        ),
        ("incomePercent", json!(100.01), percent),
        ("incomePercent", json!(-1), percent),
        ("incomePercent", json!(1.005), percent),
        ("accountId", json!("nada"), "Elige una de tus cuentas."),
    ] {
        let body = with(pocket(10, &bank), &[(field, value)]);
        assert_eq!(ana.no("POST", "pockets", body), (400, expected.into()));
    }
    let card = json!({ "id": id(2), "name": "Visa", "type": "card", "initialBalance": 0 });
    ana.ok("POST", "accounts", card);
    assert_eq!(
        ana.no("POST", "pockets", pocket(10, &id(2))).1,
        "Una tarjeta de crédito no puede tener cajitas."
    );
}

#[test]
fn the_pockets_of_an_account_never_ask_for_more_than_an_income() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let (bank, cash) = (ana.account(1, "Banco", 0), ana.account(2, "Efectivo", 0));
    let asks =
        |number, percent: f64| with(pocket(number, &bank), &[("incomePercent", json!(percent))]);
    ana.ok("POST", "pockets", asks(10, 33.33));
    ana.ok("POST", "pockets", asks(11, 33.33));
    let refused = (
        409,
        "Las otras cajitas de esta cuenta ya reparten el 66,66 % de los ingresos. Queda 33,34 %."
            .to_owned(),
    );
    assert_eq!(ana.no("POST", "pockets", asks(12, 33.35)), refused);
    ana.ok("POST", "pockets", asks(12, 33.34));
    // Each account has its own hundred.
    ana.ok(
        "POST",
        "pockets",
        with(pocket(13, &cash), &[("incomePercent", json!(100))]),
    );
    let path = format!("pockets/{}", id(12));
    assert_eq!(ana.no("PUT", &path, asks(12, 40.0)).0, 409);
    let moved = with(asks(12, 1.0), &[("accountId", json!(cash))]);
    assert_eq!(
        ana.no("PUT", &path, moved).1,
        "No se puede cambiar la cuenta de una cajita."
    );
    // A finished one leaves its part to the others, and cannot come back without room for it.
    let status = format!("{path}/status");
    ana.ok("PUT", &status, json!({ "status": "completed" }));
    ana.ok("PUT", &format!("pockets/{}", id(10)), asks(10, 50.0));
    assert_eq!(ana.no("PUT", &status, json!({ "status": "active" })).0, 409);
    assert_eq!(
        ana.no("PUT", &status, json!({ "status": "rota" })).1,
        "Elige un estado válido."
    );
}

#[test]
fn moves_money_only_if_it_is_there() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let (bank, cash) = (
        ana.account(1, "Banco", 10_000),
        ana.account(2, "Efectivo", 10_000),
    );
    for body in [pocket(10, &bank), pocket(11, &bank), pocket(12, &cash)] {
        ana.ok("POST", "pockets", body);
    }
    let movements = "pocket-movements";
    ana.ok("POST", movements, deposit(20, 10, 8000));
    ana.ok("POST", movements, deposit(20, 10, 8000));
    assert_eq!(
        ana.no("POST", movements, deposit(21, 11, 2001)),
        (409, "La cuenta solo tiene $\u{a0}2.000 disponibles.".into())
    );
    let transfer = |to: u8, amount: i64| json!({ "id": id(22), "type": "transfer", "fromPocketId": id(10), "toPocketId": id(to), "amount": amount, "note": "Paso" });
    assert_eq!(
        ana.no("POST", movements, transfer(11, 8001)).1,
        "«Cajita 10» solo tiene $\u{a0}8.000."
    );
    assert_eq!(
        ana.no("POST", movements, transfer(10, 1)).1,
        "Elige dos cajitas distintas."
    );
    assert_eq!(
        ana.no("POST", movements, transfer(12, 1)).1,
        "Solo puedes trasladar entre cajitas de la misma cuenta."
    );
    assert_eq!(
        ana.no("POST", movements, transfer(99, 1)),
        (404, "Esa cajita ya no existe.".into())
    );
    ana.ok("POST", movements, transfer(11, 3000));
    let out = json!({ "id": id(23), "type": "withdrawal", "fromPocketId": id(10), "amount": 5000, "note": "" });
    ana.ok("POST", movements, out);
    assert_eq!((balance(&ana, 10), balance(&ana, 11)), (0, 3000));
    // The money never left the account.
    assert_eq!(ana.money(&bank), (10_000, 3000));

    let list = ana.get(&format!("pockets/{}/movements", id(11)));
    assert_eq!(
        list,
        json!([{ "id": id(22), "type": "transfer", "origin": "manual", "amount": 3000, "fromPocketId": id(10),
            "toPocketId": id(11), "fromName": "Cajita 10", "toName": "Cajita 11", "note": "Paso", "date": "2025-12-29" }])
    );
}

#[test]
fn one_that_held_money_keeps_its_history() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 10_000);
    ana.ok("POST", "pockets", pocket(10, &bank));
    ana.ok("POST", "pockets", pocket(11, &bank));
    ana.ok("POST", "pocket-movements", deposit(20, 10, 100));
    let (path, status) = (
        format!("pockets/{}", id(10)),
        format!("pockets/{}/status", id(10)),
    );
    let archive = json!({ "status": "archived" });
    assert_eq!(
        ana.no("PUT", &status, archive.clone()).1,
        "Retira o traslada el dinero antes de archivar la cajita."
    );
    let out = json!({ "id": id(21), "type": "withdrawal", "fromPocketId": id(10), "amount": 100, "note": "" });
    ana.ok("POST", "pocket-movements", out);
    ana.ok("PUT", &status, archive);
    assert_eq!(
        ana.no("POST", "pocket-movements", deposit(22, 10, 1)).1,
        "Reactiva «Cajita 10» para agregarle dinero."
    );
    assert_eq!(ana.no("DELETE", &path, Json::Null).0, 409);

    // The part of the salary that used an empty one stays, without it.
    let part = "INSERT INTO salary_parts (id, user_id, name, percent, kind, pocket_id, position)
        SELECT 's', user_id, 'Ahorro', 10, 'save', id, 0 FROM pockets WHERE id = ?1";
    server.db.0.borrow().execute(part, [id(11)]).unwrap();
    ana.ok("DELETE", &format!("pockets/{}", id(11)), Json::Null);
    assert_eq!(
        server.count("SELECT count(*) FROM salary_parts WHERE pocket_id IS NULL"),
        1
    );
    assert_eq!(
        ana.no("DELETE", &format!("pockets/{}", id(11)), Json::Null)
            .0,
        404
    );
}

#[test]
fn makes_each_contribution_once() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 1_000_000);
    let monthly = [("autoAmount", json!(100_000)), ("autoDay", json!(28))];
    ana.ok("POST", "pockets", with(pocket(10, &bank), &monthly));
    assert_eq!(run(&ana), 0);
    // October, November and December.
    since(&server, "2025-10-28");
    assert_eq!(run(&ana), 3);
    assert_eq!(run(&ana), 0);
    assert_eq!(balance(&ana, 10), 300_000);
    server.now.set(START + 5 * DAY);
    assert_eq!(run(&ana), 0);

    // What goes by while it is paused is not charged.
    since(&server, "2025-08-01");
    let status = format!("pockets/{}/status", id(10));
    ana.ok("PUT", &status, json!({ "status": "paused" }));
    assert_eq!(run(&ana), 0);
    ana.ok("PUT", &status, json!({ "status": "active" }));
    assert_eq!(run(&ana), 0);
}

#[test]
fn stops_at_the_goal_and_does_not_start_again() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 1_000_000);
    let monthly = [
        ("autoAmount", json!(100_000)),
        ("autoDay", json!(1)),
        ("goalAmount", json!(150_000)),
    ];
    ana.ok("POST", "pockets", with(pocket(10, &bank), &monthly));
    since(&server, "2025-09-01");
    assert_eq!(run(&ana), 2);
    assert_eq!(balance(&ana, 10), 150_000);
    let out = json!({ "id": id(20), "type": "withdrawal", "fromPocketId": id(10), "amount": 150_000, "note": "" });
    ana.ok("POST", "pocket-movements", out);
    assert_eq!(run(&ana), 0);
    assert_eq!(balance(&ana, 10), 0);
}

#[test]
fn never_sets_aside_more_than_the_account_has() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 150_000);
    let monthly = [("autoAmount", json!(100_000)), ("autoDay", json!(1))];
    ana.ok("POST", "pockets", with(pocket(10, &bank), &monthly));
    since(&server, "2025-10-01");
    assert_eq!(run(&ana), 1);
    assert_eq!(run(&ana), 0);
    // The others come when there is money.
    ana.ok(
        "POST",
        "transactions",
        ana.movement(30, &bank, "Salario", 150_000),
    );
    assert_eq!(run(&ana), 2);
    assert_eq!(ana.money(&bank), (300_000, 300_000));
}

#[test]
fn nobody_touches_the_pockets_of_another() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    let bank = ana.account(1, "Banco", 10_000);
    ana.ok("POST", "pockets", pocket(10, &bank));
    ana.ok("POST", "pocket-movements", deposit(20, 10, 5000));
    let own = luis.account(2, "Banco de Luis", 10_000);
    luis.ok("POST", "pockets", pocket(11, &own));
    luis.ok("POST", "pocket-movements", deposit(21, 11, 100));
    let path = format!("pockets/{}", id(10));
    for (method, path, body) in [
        ("GET", path.clone(), Json::Null),
        ("GET", format!("{path}/movements"), Json::Null),
        ("PUT", path.clone(), pocket(10, &bank)),
        (
            "PUT",
            format!("{path}/status"),
            json!({ "status": "paused" }),
        ),
        ("DELETE", path.clone(), Json::Null),
        ("POST", "pockets".into(), pocket(10, &own)),
        ("POST", "pocket-movements".into(), deposit(22, 10, 1)),
        ("POST", "pocket-movements".into(), deposit(20, 11, 5000)),
        (
            "POST",
            "pocket-movements".into(),
            json!({ "id": id(23), "type": "transfer", "fromPocketId": id(10), "toPocketId": id(11), "amount": 1, "note": "" }),
        ),
    ] {
        assert_eq!(
            luis.no(method, &path, body),
            (404, "Esa cajita ya no existe.".into()),
            "{method} {path}"
        );
    }
    assert_eq!(
        luis.no("POST", "pockets", pocket(12, &bank)).1,
        "Elige una de tus cuentas."
    );
    assert_eq!(balance(&ana, 10), 5000);
    assert_eq!(luis.get("pockets").as_array().unwrap().len(), 1);
}

#[test]
fn another_day_of_the_month_does_not_repeat_the_contribution() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 1000);
    let monthly = |day: i64| {
        with(
            pocket(10, &bank),
            &[("autoAmount", json!(100)), ("autoDay", json!(day))],
        )
    };
    let pass = |days: i64| {
        for _ in 0..days {
            server.now.set(server.now.get() + DAY);
            // Using it keeps the session open.
            server.session(&ana.cookie);
        }
    };
    // The 5th of January.
    pass(7);
    ana.ok("POST", "pockets", monthly(5));
    assert_eq!(run(&ana), 1);
    ana.ok("PUT", &format!("pockets/{}", id(10)), monthly(15));
    pass(10);
    assert_eq!((run(&ana), balance(&ana, 10)), (0, 100));
    // And the next month comes as always.
    pass(31);
    assert_eq!((run(&ana), balance(&ana, 10)), (1, 200));
}
