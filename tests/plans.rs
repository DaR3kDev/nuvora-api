//! Budgets, the plan of the salary and the streak. Today is the 29 of December of 2025.

mod common;

use common::*;
use serde_json::{Value as Json, json};

const TODAY: &str = "2025-12-29";

fn spend(user: &User, number: u8, category: &str, amount: i64, date: &str) {
    let mut body = user.movement(number, &id(1), category, amount);
    body["date"] = json!(date);
    user.ok("POST", "transactions", body);
}

#[test]
fn a_budget_only_adds_up_its_category_in_the_month() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    ana.account(1, "Banco", 0);
    let (food, bus) = (ana.category("Mercado"), ana.category("Transporte"));
    let path = format!("budgets/{food}");
    ana.ok("PUT", &path, json!({ "limit": 600 }));
    let spent = json!([{ "id": food, "name": "Mercado", "limit": 600, "spent": 0 }]);
    assert_eq!(ana.get("budgets?month=2025-05"), spent);
    spend(&ana, 10, "Mercado", 100, "2025-05-01");
    spend(&ana, 11, "Mercado", 50, "2025-05-31");
    spend(&ana, 12, "Mercado", 70, "2025-06-01");
    spend(&ana, 13, "Transporte", 30, "2025-05-10");
    // The one closest to its limit goes first.
    ana.ok("PUT", &format!("budgets/{bus}"), json!({ "limit": 30 }));
    let list = ana.get("budgets?month=2025-05");
    assert_eq!(
        (&list[0]["name"], &list[1]["spent"]),
        (&json!("Transporte"), &json!(150))
    );
    assert_eq!(ana.get("budgets?month=2025-05~10")[1]["spent"], 120);

    let gone = (404, "Esa categoría de gastos ya no existe.".to_owned());
    assert_eq!(luis.no("PUT", &path, json!({ "limit": 1 })), gone);
    assert_eq!(luis.no("DELETE", &path, Json::Null), gone);
    let salary = format!("budgets/{}", ana.category("Salario"));
    assert_eq!(ana.no("PUT", &salary, json!({ "limit": 1 })), gone);
    assert_eq!(
        ana.no("PUT", &path, json!({ "limit": 0 })).1,
        "Escribe un tope mayor que cero."
    );
    assert_eq!(ana.no("GET", "budgets", Json::Null).0, 400);

    ana.ok("DELETE", &path, Json::Null);
    assert_eq!(
        ana.get("budgets?month=2025-05").as_array().unwrap().len(),
        1
    );
    assert_eq!(luis.get("budgets?month=2025-05"), json!([]));
}

fn part(number: u8, name: &str, percent: f64, kind: &str) -> Json {
    // As the database keeps it: 50, and not 50.0.
    let percent = if percent.fract() == 0.0 {
        json!(percent as i64)
    } else {
        json!(percent)
    };
    json!({ "id": id(number), "name": name, "percent": percent, "kind": kind, "categoryIds": [], "pocketId": null })
}

fn pocket(user: &User, number: u8) {
    let body = json!({ "id": id(number), "name": "Viaje", "description": "", "accountId": id(1), "goalAmount": null,
        "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": 0 });
    user.ok("POST", "pockets", body);
}

#[test]
fn says_how_each_part_of_the_salary_is_going() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    ana.account(1, "Banco", 1_000_000);
    pocket(&ana, 20);
    assert_eq!(
        ana.get("salary-plan?month=2025-12"),
        json!({ "plan": null, "total": 0, "parts": [], "unassigned": { "used": 0, "pocketed": 0, "categories": [] } })
    );
    let food = ana.category("Mercado");
    let mut needs = part(30, "Gastos", 50.0, "spend");
    needs["categoryIds"] = json!([food]);
    let savings = part(31, "Ahorro", 20.0, "save");
    let plan = json!({ "salary": 1_000_000, "parts": [needs, savings] });
    ana.ok("PUT", "salary-plan", plan.clone());
    spend(&ana, 10, "Mercado", 100_000, TODAY);
    spend(&ana, 11, "Salud", 30_000, TODAY);
    let deposit = json!({ "id": id(12), "type": "deposit", "toPocketId": id(20), "amount": 50_000, "note": "" });
    ana.ok("POST", "pocket-movements", deposit);

    let month = ana.get("salary-plan?month=2025-12");
    assert_eq!(month["plan"], plan);
    assert_eq!(
        month["parts"][0],
        json!({ "id": id(30), "name": "Gastos", "kind": "spend", "assigned": 500_000, "used": 100_000, "pocketed": 0,
            "categories": [{ "id": food, "name": "Mercado", "total": 100_000 }] })
    );
    // The only part to save counts the pockets that nobody asked for.
    let savings = &month["parts"][1];
    assert_eq!(
        (&savings["assigned"], &savings["used"]),
        (&json!(200_000), &json!(50_000))
    );
    assert_eq!(month["unassigned"]["used"], 30_000);

    // Without a fixed salary, it is the income of the month. The last part takes what is left over.
    let thirds = [33.33, 33.33, 33.34]
        .iter()
        .zip(30..)
        .map(|(percent, number)| {
            let mut one = part(number, &format!("p{number}"), *percent, "save");
            one["pocketId"] = if number == 32 {
                json!(id(20))
            } else {
                Json::Null
            };
            one
        });
    ana.ok(
        "PUT",
        "salary-plan",
        json!({ "salary": null, "parts": thirds.collect::<Vec<_>>() }),
    );
    spend(&ana, 13, "Salario", 1_000_001, TODAY);
    let month = ana.get("salary-plan?month=2025-12");
    let assigned: Vec<_> = month["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["assigned"])
        .collect();
    assert_eq!(assigned, [333_300, 333_300, 333_401]);
    assert_eq!(month["parts"][2]["pocketed"], 50_000);
    assert_eq!(month["unassigned"]["pocketed"], 0);
}

#[test]
fn replaces_the_whole_plan_or_nothing_of_it() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    ana.account(1, "Banco", 0);
    pocket(&ana, 20);
    let food = ana.category("Mercado");
    let with = |mut one: Json, key: &str, value: Json| {
        one[key] = value;
        json!({ "salary": null, "parts": [one] })
    };
    let first = with(
        part(30, "Gastos", 50.0, "spend"),
        "categoryIds",
        json!([food]),
    );
    ana.ok("PUT", "salary-plan", first.clone());
    let save = part(31, "Ahorro", 50.0, "save");
    for (body, expected) in [
        (
            with(save.clone(), "categoryIds", json!([food])),
            (400, "Una de las categorías ya no existe."),
        ),
        (
            with(save.clone(), "pocketId", json!(id(20))),
            (400, "Una de las cajitas ya no existe."),
        ),
        (
            with(save.clone(), "id", json!(id(30))),
            (409, "No se pudo guardar esa parte."),
        ),
    ] {
        assert_eq!(
            luis.no("PUT", "salary-plan", body),
            (expected.0, expected.1.into())
        );
    }
    let two = |a: Json, b: Json| json!({ "salary": null, "parts": [a, b] });
    let and = |key: &str, value: Json| {
        let (mut a, mut b) = (save.clone(), part(32, "Otra", 50.0, "save"));
        (a[key], b[key]) = (value.clone(), value);
        two(a, b)
    };
    for (body, expected) in [
        (
            json!({ "salary": null, "parts": [] }),
            "Agrega al menos una parte.",
        ),
        (
            json!({ "salary": 0, "parts": [save] }),
            "Escribe un valor mayor que cero.",
        ),
        (
            json!({ "salary": null, "parts": vec![part(31, "a", 1.0, "save"); 11] }),
            "Puedes tener máximo 10 partes.",
        ),
        (
            and("percent", json!(50.01)),
            "Las partes suman 100,02 %. El máximo es 100 %.",
        ),
        (
            two(save.clone(), part(32, "AHORRO", 1.0, "save")),
            "Hay dos partes con el mismo nombre.",
        ),
        (and("id", json!(id(33))), "Hay una parte repetida."),
        (
            and("categoryIds", json!([food])),
            "Una categoría solo puede estar en una parte.",
        ),
        (
            and("pocketId", json!(id(20))),
            "Una cajita solo puede estar en una parte.",
        ),
        (
            with(save.clone(), "percent", json!(0)),
            "Escribe un porcentaje entre 1 y 100, con máximo dos decimales.",
        ),
    ] {
        assert_eq!(ana.no("PUT", "salary-plan", body), (400, expected.into()));
    }
    assert_eq!(ana.get("salary-plan?month=2025-12")["plan"], first);
    assert_eq!(luis.get("salary-plan?month=2025-12")["plan"], Json::Null);

    ana.ok(
        "PUT",
        "salary-plan",
        json!({ "salary": 5, "parts": [save] }),
    );
    assert_eq!(
        ana.get(&format!("categories/{food}"))["salaryPartId"],
        Json::Null
    );
    ana.ok("DELETE", "salary-plan", Json::Null);
    assert_eq!(ana.get("salary-plan?month=2025-12")["plan"], Json::Null);
}

#[test]
fn counts_the_days_with_something_written() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    ana.account(1, "Banco", 0);
    for (number, day) in [
        (10, "2025-12-27"),
        (11, "2025-12-28"),
        (12, "2025-12-28"),
        (13, "2025-12-25"),
    ] {
        spend(&ana, number, "Mercado", 1, day);
    }
    let today = format!("streak?day={TODAY}");
    assert_eq!(ana.get(&today), json!({ "days": 2, "today": false }));
    // What Nuvora wrote by itself is not something that the person did.
    let mut rule = ana.movement(14, &id(1), "Mercado", 1);
    (rule["frequency"], rule["active"]) = (json!("monthly"), json!(true));
    ana.ok("POST", "recurring", rule);
    assert_eq!(ana.get(&today)["today"], false);
    for _ in 0..2 {
        let (_, streak) = ana.ask("POST", "streak", json!({ "date": TODAY }));
        assert_eq!(streak, json!({ "days": 3, "today": true }));
    }
    assert_eq!(luis.get(&today), json!({ "days": 0, "today": false }));
    ana.ok("POST", "streak", json!({ "date": "2025-12-30" }));
    for day in ["2025-12-27", "2025-12-31"] {
        assert_eq!(
            ana.no("POST", "streak", json!({ "date": day })),
            (400, "Solo puedes marcar el día de hoy.".into())
        );
    }
    assert_eq!(ana.no("GET", "streak?day=hoy", Json::Null).0, 400);
}

#[test]
fn goes_on_counting_past_the_days_it_reads_at_first() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let days = "WITH RECURSIVE ago (n) AS (SELECT 0 UNION ALL SELECT n + 1 FROM ago WHERE n < 74)
        INSERT INTO quiet_days SELECT id, date('2025-12-29', '-' || n || ' days') FROM auth_users, ago";
    server.db.0.borrow().execute_batch(days).unwrap();
    // Yesterday, tomorrow, and exactly as many as the first look reaches.
    for (day, expected) in [
        (TODAY, 75),
        ("2025-12-30", 75),
        ("2025-12-14", 60),
        ("2025-12-31", 0),
    ] {
        assert_eq!(
            ana.get(&format!("streak?day={day}"))["days"],
            expected,
            "{day}"
        );
    }
}
