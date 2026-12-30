//! Debts and what is paid of them.

mod common;

use common::*;
use serde_json::{Value as Json, json};

fn debt(number: u8, kind: &str, amount: i64, account: Option<&str>) -> Json {
    json!({
        "id": id(number), "kind": kind, "person": "Luz", "amount": amount, "accountId": account,
        "date": "2025-12-01", "dueDate": null, "note": ""
    })
}

fn payment(number: u8, amount: i64, account: Option<&str>) -> Json {
    json!({ "id": id(number), "amount": amount, "accountId": account, "date": "2025-12-10" })
}

#[test]
fn moves_the_accounts_without_being_an_income() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 1000);
    ana.ok("POST", "debts", debt(10, "owe", 500, Some(&bank)));
    ana.ok("POST", "debts", debt(10, "owe", 500, Some(&bank)));
    assert_eq!(ana.money(&bank).0, 1500);
    ana.ok("POST", "debts", debt(11, "lent", 200, Some(&bank)));
    assert_eq!(ana.money(&bank).0, 1300);
    // It was before using Nuvora.
    ana.ok("POST", "debts", debt(12, "owe", 900, None));
    let payments = format!("debts/{}/payments", id(10));
    ana.ok("POST", &payments, payment(20, 100, Some(&bank)));
    ana.ok("POST", &payments, payment(20, 100, Some(&bank)));
    ana.ok(
        "POST",
        &format!("debts/{}/payments", id(11)),
        payment(21, 50, Some(&bank)),
    );
    assert_eq!(ana.money(&bank).0, 1250);

    let list = ana.get("debts");
    let first = list
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["id"] == json!(id(10)))
        .unwrap();
    let mut expected = debt(10, "owe", 500, Some(&bank));
    expected["paid"] = json!(100);
    expected["payments"] = json!([payment(20, 100, Some(&bank))]);
    assert_eq!(first, &expected);

    ana.ok(
        "PUT",
        &format!("{payments}/{}", id(20)),
        payment(20, 300, None),
    );
    assert_eq!(ana.money(&bank).0, 1350);
    ana.ok("DELETE", &format!("{payments}/{}", id(20)), Json::Null);
    ana.ok("POST", &payments, payment(22, 500, Some(&bank)));
    ana.ok("DELETE", &format!("debts/{}", id(10)), Json::Null);
    assert_eq!(ana.money(&bank).0, 850);
    assert_eq!(server.count("SELECT count(*) FROM debt_payments"), 1);
}

#[test]
fn never_has_more_paid_than_it_was() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    ana.ok("POST", "debts", debt(10, "owe", 1000, None));
    let (path, payments) = (
        format!("debts/{}", id(10)),
        format!("debts/{}/payments", id(10)),
    );
    ana.ok("POST", &payments, payment(20, 600, None));
    let refused = |paid: &str, amount: &str| {
        (
            409,
            format!("Los abonos sumarían $\u{a0}{paid}, más que la deuda de $\u{a0}{amount}."),
        )
    };
    assert_eq!(
        ana.no("POST", &payments, payment(21, 401, None)),
        refused("1.001", "1.000")
    );
    ana.ok("POST", &payments, payment(21, 400, None));
    let second = format!("{payments}/{}", id(21));
    assert_eq!(
        ana.no("PUT", &second, payment(21, 401, None)),
        refused("1.001", "1.000")
    );
    ana.ok("PUT", &second, payment(21, 300, None));
    assert_eq!(
        ana.no("PUT", &path, debt(10, "owe", 899, None)),
        refused("900", "899")
    );
    ana.ok("PUT", &path, debt(10, "owe", 900, None));
    assert_eq!(ana.get("debts")[0]["paid"], 900);
}

#[test]
fn says_what_is_wrong_with_a_debt() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    for (field, value, expected) in [
        ("kind", json!("regalo"), "Elige si debes o te deben."),
        ("person", json!(" "), "Escribe con quién es la deuda."),
        ("amount", json!("5"), "El valor debe ser un número entero."),
        ("accountId", json!(""), "Elige una cuenta."),
        ("accountId", json!("nada"), "Elige una de tus cuentas."),
        (
            "date",
            json!("2025-02-30"),
            "Escribe la fecha como AAAA-MM-DD.",
        ),
        (
            "dueDate",
            json!("2025-11-30"),
            "La fecha para pagar no puede ser antes de la deuda.",
        ),
        (
            "note",
            json!("a".repeat(121)),
            "La nota admite máximo 120 caracteres.",
        ),
    ] {
        let mut body = debt(10, "owe", 1000, None);
        body[field] = value;
        assert_eq!(ana.no("POST", "debts", body), (400, expected.into()));
    }
}

#[test]
fn an_archived_account_only_keeps_what_it_had() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    ana.ok("POST", "debts", debt(10, "owe", 1000, Some(&bank)));
    let payments = format!("debts/{}/payments", id(10));
    ana.ok("POST", &payments, payment(20, 1000, Some(&bank)));
    ana.ok(
        "PUT",
        &format!("accounts/{bank}/status"),
        json!({ "archived": true }),
    );
    let mut corrected = debt(10, "owe", 1000, Some(&bank));
    corrected["person"] = json!("Luz Marina");
    ana.ok("PUT", &format!("debts/{}", id(10)), corrected);
    ana.ok(
        "PUT",
        &format!("{payments}/{}", id(20)),
        payment(20, 1000, Some(&bank)),
    );
    assert_eq!(
        ana.no("POST", "debts", debt(11, "owe", 1, Some(&bank))).0,
        409
    );
}

#[test]
fn nobody_touches_the_debts_of_another() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    let bank = ana.account(1, "Banco", 0);
    ana.ok("POST", "debts", debt(10, "owe", 1000, Some(&bank)));
    ana.ok(
        "POST",
        &format!("debts/{}/payments", id(10)),
        payment(20, 100, None),
    );
    luis.ok("POST", "debts", debt(11, "owe", 1000, None));
    let before = ana.get("debts");
    let (theirs, own) = (format!("debts/{}", id(10)), format!("debts/{}", id(11)));
    let paid = id(20);
    for (method, path, body) in [
        ("POST", "debts".to_owned(), debt(10, "owe", 1000, None)),
        ("PUT", theirs.clone(), debt(10, "owe", 5, None)),
        ("DELETE", theirs.clone(), Json::Null),
        ("POST", format!("{theirs}/payments"), payment(21, 1, None)),
        ("POST", format!("{own}/payments"), payment(20, 100, None)),
        (
            "PUT",
            format!("{theirs}/payments/{paid}"),
            payment(20, 1, None),
        ),
        (
            "PUT",
            format!("{own}/payments/{paid}"),
            payment(20, 1, None),
        ),
        ("DELETE", format!("{theirs}/payments/{paid}"), Json::Null),
        ("DELETE", format!("{own}/payments/{paid}"), Json::Null),
    ] {
        assert_eq!(luis.no(method, &path, body).0, 404, "{method} {path}");
    }
    assert_eq!(
        luis.no("POST", "debts", debt(12, "owe", 1, Some(&bank))).1,
        "Elige una de tus cuentas."
    );
    assert_eq!(ana.get("debts"), before);
    assert_eq!(luis.get("debts").as_array().unwrap().len(), 1);
}
