//! Accounts, categories, movements and transfers.

mod common;

use common::*;
use serde_json::{Value as Json, json};

/// Someone signed in, with an account and the starting categories.
struct User<'a> {
    server: &'a Server,
    cookie: String,
}

impl<'a> User<'a> {
    fn new(server: &'a Server, name: &str) -> Self {
        let cookie = cookie(&server.sign_up(name));
        Self { server, cookie }
    }

    fn ask(&self, method: &str, path: &str, body: Json) -> (u16, Json) {
        let answer = self
            .server
            .as_user(&self.cookie, method, &format!("/api/{path}"), body);
        (answer.status, json_of(&answer))
    }

    fn get(&self, path: &str) -> Json {
        let (status, body) = self.ask("GET", path, Json::Null);
        assert_eq!(status, 200, "{path} {body}");
        body
    }

    fn ok(&self, method: &str, path: &str, body: Json) {
        let (status, answer) = self.ask(method, path, body.clone());
        assert_eq!(status, 200, "{method} {path} {body} {answer}");
    }

    /// What it says when it is not possible.
    fn no(&self, method: &str, path: &str, body: Json) -> (u16, String) {
        let (status, answer) = self.ask(method, path, body);
        (status, answer["error"].as_str().unwrap_or_default().into())
    }

    fn account(&self, number: u8, name: &str, balance: i64) -> String {
        let id = id(number);
        let body = json!({ "id": id, "name": name, "type": "bank", "initialBalance": balance });
        self.ok("POST", "accounts", body);
        id
    }

    fn category(&self, name: &str) -> String {
        let all = self.get("categories");
        let found = all
            .as_array()
            .unwrap()
            .iter()
            .find(|one| one["name"] == name);
        found.unwrap()["id"].as_str().unwrap().into()
    }

    fn movement(&self, number: u8, account: &str, category: &str, amount: i64) -> Json {
        let kind = if category == "Salario" {
            "income"
        } else {
            "expense"
        };
        json!({
            "id": id(number), "type": kind, "amount": amount, "accountId": account,
            "categoryId": self.category(category), "date": "2025-12-29", "note": "Una nota"
        })
    }

    /// Balance and what the pockets hold.
    fn money(&self, account: &str) -> (i64, i64) {
        let account = self.get(&format!("accounts/{account}"));
        (
            account["balance"].as_i64().unwrap(),
            account["reserved"].as_i64().unwrap(),
        )
    }
}

fn id(number: u8) -> String {
    format!("00000000-0000-4000-8000-0000000000{number:02}")
}

fn pocket(server: &Server, id: &str, account: &str, percent: f64, goal: Option<i64>) {
    let user = "(SELECT user_id FROM accounts WHERE id = ?2)";
    let sql = format!(
        "INSERT INTO pockets (id, user_id, account_id, name, income_percent, goal_amount) VALUES (?1, {user}, ?2, ?1, ?3, ?4)"
    );
    server
        .db
        .0
        .borrow()
        .execute(&sql, (id, account, percent, goal))
        .unwrap();
}

#[test]
fn an_account_is_saved_once() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let body = json!({ "id": id(1), "name": " Banco ", "type": "bank", "initialBalance": 5000 });
    ana.ok("POST", "accounts", body.clone());
    // The answer got lost and the app sends it again.
    ana.ok("POST", "accounts", body.clone());
    ana.account(2, "ahorros", 0);
    ana.account(3, "Ábaco", 0);
    let list = ana.get("accounts");
    let names: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["name"])
        .collect();
    assert_eq!(names, ["ahorros", "Banco", "Ábaco"]);
    assert_eq!(
        list[1],
        json!({ "id": id(1), "name": "Banco", "type": "bank", "initialBalance": 5000, "archived": false,
            "creditLimit": null, "cutoffDay": null, "paymentDay": null, "balance": 5000, "reserved": 0 })
    );
    let mut changed = body;
    changed["initialBalance"] = json!(6000);
    assert_eq!(ana.no("POST", "accounts", changed).0, 409);
}

#[test]
fn says_what_is_wrong_with_a_form() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let good = json!({ "id": id(1), "name": "Visa", "type": "card", "initialBalance": 0, "cutoffDay": 15, "paymentDay": 5 });
    for (field, value, expected) in [
        ("id", json!("1"), "Falta el identificador de la operación."),
        ("name", json!("  "), "Escribe un nombre para la cuenta."),
        (
            "name",
            json!("a".repeat(41)),
            "El nombre admite máximo 40 caracteres.",
        ),
        ("type", json!("crypto"), "Elige un tipo de cuenta."),
        (
            "initialBalance",
            json!(1.5),
            "El saldo inicial debe ser un número entero.",
        ),
        (
            "initialBalance",
            json!(-1_000_000_000_000_i64),
            "El saldo inicial es demasiado grande.",
        ),
        ("creditLimit", json!(0), "Escribe un cupo mayor que cero."),
        (
            "cutoffDay",
            json!(32),
            "Escribe un día de corte entre 1 y 31.",
        ),
        (
            "cutoffDay",
            Json::Null,
            "Escribe los dos días, el de corte y el de pago, o ninguno.",
        ),
    ] {
        let mut body = good.clone();
        body[field] = value;
        assert_eq!(ana.no("POST", "accounts", body), (400, expected.into()));
    }
    assert_eq!(
        ana.no("POST", "accounts", json!([])),
        (400, "El JSON no es válido.".into())
    );
    ana.ok("POST", "accounts", good);
    // Older versions do not send the days: they stay.
    ana.ok(
        "PUT",
        &format!("accounts/{}", id(1)),
        json!({ "name": "Visa oro", "type": "card", "initialBalance": 0 }),
    );
    assert_eq!(ana.get(&format!("accounts/{}", id(1)))["cutoffDay"], 15);
    // It is no longer a card.
    ana.ok(
        "PUT",
        &format!("accounts/{}", id(1)),
        json!({ "name": "Visa", "type": "bank", "initialBalance": 0 }),
    );
    assert_eq!(
        ana.get(&format!("accounts/{}", id(1)))["cutoffDay"],
        Json::Null
    );
}

#[test]
fn only_an_empty_account_is_archived_or_deleted() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let (path, status) = (
        format!("accounts/{bank}"),
        format!("accounts/{bank}/status"),
    );
    ana.ok(
        "POST",
        "transactions",
        ana.movement(9, &bank, "Mercado", 1000),
    );
    let archive = json!({ "archived": true });
    assert_eq!(ana.no("DELETE", &path, Json::Null).0, 409);
    assert_eq!(
        ana.no("PUT", &status, archive.clone()),
        (
            409,
            "Para archivarla debe quedar en $\u{a0}0. Pasa el saldo a otra cuenta.".into()
        )
    );
    assert_eq!(ana.get(&path)["archived"], false);
    ana.ok(
        "POST",
        "transactions",
        ana.movement(8, &bank, "Salario", 1000),
    );
    pocket(&server, "p", &bank, 0.0, None);
    assert_eq!(
        ana.no("PUT", &status, archive.clone()).1,
        "Primero archiva o completa sus cajitas."
    );
    let card = json!({ "name": "Banco", "type": "card", "initialBalance": 0 });
    assert_eq!(ana.no("PUT", &path, card).0, 409);
    server
        .db
        .0
        .borrow()
        .execute_batch("DELETE FROM pockets")
        .unwrap();
    ana.ok("PUT", &status, archive);

    // Nothing new goes in, but what it had can be corrected.
    let movement = ana.movement(7, &bank, "Mercado", 500);
    assert_eq!(
        ana.no("POST", "transactions", movement),
        (
            409,
            "«Banco» está archivada. Reactívala para usarla.".into()
        )
    );
    ana.ok(
        "PUT",
        &format!("transactions/{}", id(9)),
        ana.movement(9, &bank, "Transporte", 1000),
    );
    ana.ok("PUT", &status, json!({ "archived": false }));
    for number in [8, 9] {
        ana.ok(
            "DELETE",
            &format!("transactions/{}", id(number)),
            Json::Null,
        );
    }
    ana.ok("DELETE", &path, Json::Null);
    assert_eq!(
        ana.no("DELETE", &path, Json::Null),
        (404, "Esa cuenta ya no existe.".into())
    );
}

#[test]
fn a_used_category_keeps_its_type() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let body = json!({ "id": id(2), "name": "Mascotas", "type": "expense", "icon": "pets" });
    ana.ok("POST", "categories", body.clone());
    ana.ok("POST", "categories", body.clone());
    let path = format!("categories/{}", id(2));
    let as_income =
        json!({ "name": "Mascotas", "type": "income", "icon": "pets", "salaryPartId": "x" });
    ana.ok("PUT", &path, as_income.clone());
    assert_eq!(ana.get(&path)["salaryPartId"], Json::Null);
    ana.ok("PUT", &path, body.clone());
    ana.ok(
        "POST",
        "transactions",
        ana.movement(9, &bank, "Mascotas", 1000),
    );
    assert_eq!(ana.no("PUT", &path, as_income).0, 409);
    assert_eq!(ana.no("DELETE", &path, Json::Null).0, 409);
    let mut in_part = body;
    in_part["salaryPartId"] = json!("nothing");
    assert_eq!(
        ana.no("PUT", &path, in_part).1,
        "Esa parte del salario ya no existe."
    );
    ana.ok("DELETE", &format!("transactions/{}", id(9)), Json::Null);
    ana.ok("DELETE", &path, Json::Null);
}

#[test]
fn an_income_goes_to_its_pockets_and_comes_back() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    pocket(&server, "viaje", &bank, 12.5, None);
    pocket(&server, "meta", &bank, 50.0, Some(30_000));
    let path = format!("transactions/{}", id(9));
    let income = |amount| ana.movement(9, &bank, "Salario", amount);
    ana.ok("POST", "transactions", income(100_001));
    // Twelve and a half, rounded down, and what the goal needed.
    assert_eq!(ana.money(&bank), (100_001, 12_500 + 30_000));
    // Sent again, nothing is shared twice.
    ana.ok("POST", "transactions", income(100_001));
    assert_eq!(ana.money(&bank), (100_001, 42_500));

    ana.ok("PUT", &path, income(20_000));
    assert_eq!(ana.money(&bank), (20_000, 2500 + 10_000));
    // Only the note changes.
    let mut noted = income(20_000);
    noted["note"] = json!("Otra");
    let before = server.count("SELECT count(*) FROM pocket_movements");
    ana.ok("PUT", &path, noted);
    assert_eq!(
        server.count("SELECT count(*) FROM pocket_movements"),
        before
    );

    // It was an expense after all, and then an income again.
    ana.ok("PUT", &path, ana.movement(9, &bank, "Mercado", 20_000));
    assert_eq!(ana.money(&bank), (-20_000, 0));
    ana.ok("PUT", &path, income(20_000));
    assert_eq!(ana.money(&bank), (20_000, 12_500));
    ana.ok("DELETE", &path, Json::Null);
    assert_eq!(ana.money(&bank), (0, 0));
    // With the same id again, as after undoing: the ids of its movements do not repeat.
    ana.ok("POST", "transactions", income(20_000));
    assert_eq!(ana.money(&bank), (20_000, 12_500));
}

#[test]
fn a_pocket_never_holds_more_than_there_is() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", -9000);
    pocket(&server, "todo", &bank, 100.0, None);
    ana.ok(
        "POST",
        "transactions",
        ana.movement(9, &bank, "Salario", 10_000),
    );
    assert_eq!(ana.money(&bank), (1000, 1000));
}

#[test]
fn a_transfer_does_not_take_what_the_pockets_hold() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let (bank, cash) = (ana.account(1, "Banco", 0), ana.account(2, "Efectivo", 0));
    pocket(&server, "viaje", &bank, 40.0, None);
    ana.ok(
        "POST",
        "transactions",
        ana.movement(9, &bank, "Salario", 10_000),
    );
    let transfer = |amount: i64, from: &str, to: &str| json!({ "id": id(5), "amount": amount, "fromAccountId": from, "toAccountId": to, "date": "2025-12-29" });
    let refused = (
        409,
        "Banco solo tiene $\u{a0}6.000 fuera de las cajitas.".into(),
    );
    assert_eq!(
        ana.no("POST", "transfers", transfer(6001, &bank, &cash)),
        refused
    );
    assert_eq!(ana.get("transfers?month=2025-12"), json!([]));
    ana.ok("POST", "transfers", transfer(6000, &bank, &cash));
    ana.ok("POST", "transfers", transfer(6000, &bank, &cash));
    assert_eq!(
        ana.no("POST", "transfers", transfer(5000, &bank, &cash)).0,
        409
    );
    assert_eq!((ana.money(&bank).0, ana.money(&cash).0), (4000, 6000));

    let path = format!("transfers/{}", id(5));
    ana.ok("PUT", &path, transfer(5000, &bank, &cash));
    // The other way around it is fine: without pockets it can go below zero.
    ana.ok("PUT", &path, transfer(2000, &cash, &bank));
    assert_eq!((ana.money(&bank).0, ana.money(&cash).0), (12_000, -2000));
    // Spent, so giving back what it received would leave the pocket without its money.
    ana.ok(
        "POST",
        "transactions",
        ana.movement(8, &bank, "Mercado", 7000),
    );
    assert_eq!(
        ana.no("DELETE", &path, Json::Null),
        (
            409,
            "Banco solo tiene $\u{a0}1.000 fuera de las cajitas.".into()
        )
    );
    assert_eq!(ana.no("PUT", &path, transfer(500, &bank, &cash)).0, 409);
    ana.ok("DELETE", &format!("transactions/{}", id(8)), Json::Null);
    ana.ok("DELETE", &path, Json::Null);
    assert_eq!(ana.money(&bank).0, 10_000);
    assert_eq!(
        ana.no("POST", "transfers", transfer(1, &bank, &bank)).1,
        "Elige dos cuentas distintas."
    );
}

#[test]
fn finds_a_movement_by_what_it_says() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let (bank, cash) = (ana.account(1, "Banco", 0), ana.account(2, "Efectivo", 0));
    let mut coffee = ana.movement(3, &bank, "Restaurantes", 50_000);
    coffee["note"] = json!("CAFÉ con Íñigo 100%");
    ana.ok("POST", "transactions", coffee);
    ana.ok(
        "POST",
        "transactions",
        ana.movement(4, &cash, "Salario", 70_000),
    );
    let transfer = json!({ "id": id(5), "amount": 50_000, "fromAccountId": bank, "toAccountId": cash, "date": "2025-12-01", "note": "Café" });
    ana.ok("POST", "transfers", transfer);
    // How many movements and transfers each search finds.
    for (query, expected) in [
        ("text=cafe", (1, 1)),
        ("text=caf%C3%A9+inigo", (1, 0)),
        ("text=%24%2050.000", (1, 1)),
        ("text=50000&kind=expense", (1, 0)),
        ("text=50000&kind=income", (0, 0)),
        ("kind=transfer", (0, 1)),
        ("text=efectivo", (1, 1)),
        ("from=2025-12-02", (2, 0)),
        ("to=2025-12-02", (0, 1)),
        ("min=60000", (1, 0)),
        ("max=60000", (1, 1)),
        ("text=100%25", (1, 0)),
        ("text=%27%20OR%201%3D1%20--", (0, 0)),
        ("text=nada", (0, 0)),
    ] {
        let found = ana.get(&format!("transactions/search?{query}"));
        let count = |key: &str| found[key].as_array().unwrap().len();
        assert_eq!(
            (count("transactions"), count("transfers")),
            expected,
            "{query}"
        );
        assert_eq!(found["count"], expected.0, "{query}");
    }
    let all = ana.get("transactions/search?min=1");
    assert_eq!(
        (&all["income"], &all["expense"]),
        (&json!(70_000), &json!(50_000))
    );
    for wrong in ["", "text=+", "kind=nada", "from=ayer", "min=-1", "min=1.5"] {
        assert_eq!(
            ana.no("GET", &format!("transactions/search?{wrong}"), Json::Null)
                .0,
            400,
            "{wrong}"
        );
    }
}

#[test]
fn lists_the_month_of_each_person() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    for (number, date) in [
        (3, "2025-11-24"),
        (4, "2025-11-25"),
        (5, "2025-12-24"),
        (6, "2025-12-25"),
    ] {
        let mut movement = ana.movement(number, &bank, "Mercado", 1000);
        movement["date"] = json!(date);
        ana.ok("POST", "transactions", movement);
    }
    let days = |month: &str| {
        let list = ana.get(&format!("transactions?month={month}"));
        list.as_array()
            .unwrap()
            .iter()
            .map(|one| one["date"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(days("2025-12"), ["2025-12-25", "2025-12-24"]);
    // Paid on the 25.
    assert_eq!(days("2025-12~25"), ["2025-12-24", "2025-11-25"]);
    assert_eq!(ana.no("GET", "transactions?month=12", Json::Null).0, 400);
    assert_eq!(ana.no("GET", "transactions", Json::Null).0, 400);
}

/// The most important one: whoever knows an id still cannot see it, use it, change it or delete it.
#[test]
fn nobody_touches_the_records_of_another() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    let (bank, cash) = (ana.account(1, "Banco", 0), ana.account(2, "Efectivo", 0));
    ana.ok(
        "POST",
        "transactions",
        ana.movement(3, &bank, "Mercado", 1000),
    );
    let transfer = json!({ "id": id(4), "amount": 100, "fromAccountId": bank, "toAccountId": cash, "date": "2025-12-29" });
    ana.ok("POST", "transfers", transfer.clone());
    let category = ana.category("Salud");
    let seen = || {
        [
            "accounts",
            "categories",
            "transactions?month=2025-12",
            "transfers?month=2025-12",
        ]
        .map(|path| ana.get(path))
    };
    let before = seen();

    let account = json!({ "id": bank, "name": "Mía", "type": "bank", "initialBalance": 1 });
    let own_category = json!({ "id": category, "name": "Mía", "type": "expense", "icon": "pets" });
    let own = luis.account(50, "Banco de Luis", 0);
    let movement = luis.movement(3, &own, "Mercado", 1000);
    let mut own_transfer = transfer.clone();
    own_transfer["toAccountId"] = json!(own);
    for (path, body) in [
        (format!("accounts/{bank}"), account.clone()),
        (format!("categories/{category}"), own_category.clone()),
        (format!("transactions/{}", id(3)), movement.clone()),
        (format!("transfers/{}", id(4)), own_transfer.clone()),
    ] {
        assert_eq!(luis.no("GET", &path, Json::Null).0, 404, "{path}");
        assert_eq!(luis.no("PUT", &path, body).0, 404, "{path}");
        assert_eq!(luis.no("DELETE", &path, Json::Null).0, 404, "{path}");
    }
    let status = format!("accounts/{bank}/status");
    assert_eq!(luis.no("PUT", &status, json!({ "archived": false })).0, 404);
    assert_eq!(
        luis.no("GET", &format!("accounts/{bank}/card"), Json::Null)
            .0,
        404
    );
    // With the id of a record of somebody else, or using one inside theirs.
    assert_eq!(luis.no("POST", "accounts", account).0, 404);
    assert_eq!(luis.no("POST", "categories", own_category).0, 404);
    assert_eq!(luis.no("POST", "transactions", movement).0, 404);
    assert_eq!(luis.no("POST", "transfers", transfer).0, 404);
    let mut in_theirs = luis.movement(60, &bank, "Mercado", 1000);
    assert_eq!(
        luis.no("POST", "transactions", in_theirs.clone()).1,
        "Elige una de tus cuentas."
    );
    in_theirs["accountId"] = json!(own);
    in_theirs["categoryId"] = json!(category);
    assert_eq!(luis.no("POST", "transactions", in_theirs).0, 400);
    own_transfer["id"] = json!(id(61));
    assert_eq!(
        luis.no("POST", "transfers", own_transfer).1,
        "Elige una de tus cuentas."
    );
    assert_eq!(luis.get("transactions/search?min=1")["count"], 0);
    assert_eq!(seen(), before);
}

#[test]
fn a_closed_session_changes_nothing() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    ana.ok(
        "POST",
        "transactions",
        ana.movement(9, &bank, "Mercado", 1000),
    );
    let new_movement = ana.movement(8, &bank, "Salario", 1000);
    server.now.set(START + 8 * DAY);
    let account = json!({ "id": id(2), "name": "Otra", "type": "bank", "initialBalance": 0 });
    let movement = format!("transactions/{}", id(9));
    for (method, path, body) in [
        ("GET", "accounts", Json::Null),
        ("POST", "accounts", account.clone()),
        ("PUT", &format!("accounts/{bank}"), account),
        ("POST", "transactions", new_movement),
        ("DELETE", &movement, Json::Null),
    ] {
        assert_eq!(
            ana.no(method, path, body),
            (401, "Tu sesión terminó. Vuelve a entrar.".into()),
            "{method} {path}"
        );
    }
    assert_eq!(server.count("SELECT count(*) FROM accounts"), 1);
    assert_eq!(server.count("SELECT count(*) FROM transactions"), 1);
    assert_eq!(
        server.count("SELECT count(*) FROM accounts WHERE user_id IS NULL"),
        0
    );
    let answer = server.send("GET", "/api/accounts", &[], "");
    assert_eq!(answer.status, 401);
}
