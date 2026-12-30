//! What is read of everything recorded, and what comes in and goes out as a file.

use crate::common::*;
use serde_json::{Value as Json, json};

fn add(user: &User, number: u8, category: &str, amount: i64, date: &str) {
    let mut body = user.movement(number, &id(1), category, amount);
    body["date"] = json!(date);
    user.ok("POST", "transactions", body);
}

#[test]
fn everything_adds_up_the_same_movements_in_the_same_month() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    ana.account(1, "Banco", 500);
    ana.account(2, "Efectivo", 0);
    // The days on each side of the limits.
    add(&ana, 10, "Mercado", 1, "2025-04-24");
    add(&ana, 11, "Salario", 2000, "2025-04-25");
    add(&ana, 12, "Mercado", 10, "2025-04-25");
    add(&ana, 13, "Salud", 100, "2025-05-24");
    add(&ana, 14, "Mercado", 1000, "2025-05-25");

    let summary = ana.get("summary?month=2025-05~25");
    assert_eq!(
        summary,
        json!({
            "balance": 1389, "reserved": 0, "accountCount": 2, "income": 2000, "expense": 110,
            "expensesByCategory": [
                { "id": ana.category("Salud"), "name": "Salud", "icon": "health", "total": 100 },
                { "id": ana.category("Mercado"), "name": "Mercado", "icon": "cart", "total": 10 }
            ]
        })
    );
    // Without another start, the months are still those of the calendar.
    assert_eq!(ana.get("summary?month=2025-05")["expense"], 1100);

    let history = ana.get("history?month=2025-06~25");
    let months = history["months"].as_array().unwrap();
    assert_eq!(months.len(), 6);
    assert_eq!(
        months[3..],
        [
            json!({ "month": "2025-04~25", "income": 0, "expense": 1 }),
            json!({ "month": "2025-05~25", "income": 2000, "expense": 110 }),
            json!({ "month": "2025-06~25", "income": 0, "expense": 1000 }),
        ]
    );
    let food = history["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["name"] == "Mercado");
    assert_eq!(food.unwrap()["totals"], json!([0, 0, 0, 1, 10, 1000]));

    assert_eq!(luis.get("summary?month=2025-05")["balance"], 0);
    assert_eq!(luis.get("history?month=2025-06")["categories"], json!([]));
    for path in ["summary", "history?month=mayo"] {
        assert_eq!(
            ana.no("GET", path, Json::Null),
            (400, "Usa el formato AAAA-MM para el mes.".into())
        );
    }
}

#[test]
fn exports_everything_from_the_newest() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    let (bank, cash) = (
        ana.account(1, "Banco", 1000),
        ana.account(2, "Efectivo; caja", 0),
    );
    let mut formula = ana.movement(10, &bank, "Mercado", 5000);
    (formula["date"], formula["note"]) = (json!("2025-05-01"), json!("=1+1;\"x\""));
    ana.ok("POST", "transactions", formula);
    let transfer = json!({ "id": id(11), "amount": 7, "fromAccountId": bank, "toAccountId": cash, "date": "2025-05-03" });
    ana.ok("POST", "transfers", transfer);
    let debt = json!({ "id": id(12), "kind": "owe", "person": "Luz", "amount": 9000, "accountId": null, "date": "2025-05-02",
        "dueDate": null, "note": "del viaje" });
    ana.ok("POST", "debts", debt);
    let payment = json!({ "id": id(13), "amount": 20, "accountId": bank, "date": "2025-05-04" });
    ana.ok("POST", &format!("debts/{}/payments", id(12)), payment);
    add(&ana, 14, "Salario", 9000, "2025-05-05");
    for number in [20, 21] {
        let pocket = json!({ "id": id(number), "name": format!("P{number}"), "description": "", "accountId": bank,
            "goalAmount": null, "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": 0 });
        ana.ok("POST", "pockets", pocket);
    }
    let file = |user: &User| user.get("export")["csv"].as_str().unwrap().to_owned();
    let deposit =
        json!({ "id": id(15), "type": "deposit", "toPocketId": id(20), "amount": 3, "note": "" });
    ana.ok("POST", "pocket-movements", deposit);
    server
        .db
        .0
        .borrow()
        .execute_batch("UPDATE pocket_movements SET date = '2025-05-06'")
        .unwrap();
    let passed = json!({ "id": id(16), "type": "transfer", "fromPocketId": id(20), "toPocketId": id(21), "amount": 2, "note": "" });
    ana.ok("POST", "pocket-movements", passed);
    let expected = [
        "\u{feff}Fecha;Tipo;Valor;Cuenta;Cuenta de destino;Categoría;Cajita;Cajita de destino;Nota",
        "2025-12-29;Traslado entre cajitas;2;;;;P20;P21;",
        "2025-05-06;Aporte a cajita;3;;;;P20;;",
        "2025-05-05;Ingreso;9000;Banco;;Salario;;;Una nota",
        "2025-05-04;Abono pagado;20;Banco;;;;;Luz",
        "2025-05-03;Transferencia;7;Banco;\"Efectivo; caja\";;;;",
        "2025-05-02;Préstamo recibido;9000;;;;;;Luz, del viaje",
        "2025-05-01;Gasto;5000;Banco;;Mercado;;;\"'=1+1;\"\"x\"\"\"",
        "",
    ];
    assert_eq!(file(&ana), expected.join("\r\n"));
    assert_eq!(ana.get("export")["count"], 7);
    assert_eq!(file(&luis).lines().count(), 1);
}

#[test]
fn a_search_adds_up_even_what_it_does_not_show() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let row = |category: &str, amount: i64, copy: i64| {
        let mut one = ana.movement(10, &bank, category, amount);
        one["copy"] = json!(copy);
        one
    };
    let mut rows: Vec<_> = (0..120).map(|copy| row("Mercado", 10, copy)).collect();
    rows.push(row("Salario", 700, 0));
    ana.ok("POST", "import", json!({ "rows": rows }));
    let totals = |query: &str| {
        let found = ana.get(&format!("transactions/search?{query}"));
        let shown = found["transactions"].as_array().unwrap().len();
        (
            shown,
            found["count"].clone(),
            found["income"].clone(),
            found["expense"].clone(),
        )
    };
    assert_eq!(
        totals("text=nota"),
        (100, json!(121), json!(700), json!(1200))
    );
    assert_eq!(totals("text=salario"), (1, json!(1), json!(700), json!(0)));
    for nothing in ["text=nada", "kind=transfer"] {
        assert_eq!(totals(nothing), (0, json!(0), json!(0), json!(0)));
    }
}

#[test]
fn the_largest_import_fits_in_a_request() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let rows: Vec<_> = (0..150)
        .map(|copy| {
            let mut one = ana.movement(10, &bank, "Mercado", 999_999_999);
            // The letters that take the most space.
            one["note"] = json!("€".repeat(120));
            one["copy"] = json!(copy);
            one
        })
        .collect();
    let body = json!({ "rows": rows });
    let size = body.to_string().len();
    assert!((64 * 1024..nuvora_api::MAX_BODY).contains(&size), "{size}");
    ana.ok("POST", "import", body);
}

#[test]
fn an_import_adds_each_movement_once_and_can_be_undone() {
    let server = Server::new();
    let (ana, luis) = (User::new(&server, "ana"), User::new(&server, "luis"));
    let bank = ana.account(1, "Banco", 1000);
    let row = |category: &str, amount: i64, copy: i64| {
        let mut one = ana.movement(10, &bank, category, amount);
        one["copy"] = json!(copy);
        one
    };
    let rows =
        json!({ "rows": [row("Mercado", 5, 0), row("Mercado", 5, 1), row("Salario", 90, 0)] });
    let import = |user: &User, body: &Json| {
        let (status, answer) = user.ask("POST", "import", body.clone());
        assert_eq!(status, 200, "{answer}");
        answer["ids"].clone()
    };
    let ids = import(&ana, &rows);
    assert_eq!(
        (ids.as_array().unwrap().len(), ana.money(&bank).0),
        (3, 1080)
    );
    assert_eq!(import(&ana, &rows), json!([]));

    let gone = (
        400,
        "Una cuenta o categoría ya no está disponible. Vuelve a elegirlas.".to_owned(),
    );
    assert_eq!(luis.no("POST", "import", rows), gone);
    let mut wrong = row("Mercado", 5, 2);
    wrong["type"] = json!("income");
    assert_eq!(
        ana.no(
            "POST",
            "import",
            json!({ "rows": [row("Salario", 1, 0), wrong] })
        ),
        gone
    );
    for (body, expected) in [
        (json!({ "rows": [] }), "No hay movimientos para importar."),
        (
            json!({ "rows": [row("Mercado", 0, 0)] }),
            "Escribe un valor mayor que cero.",
        ),
        (
            json!({ "rows": vec![row("Mercado", 1, 0); 151] }),
            "Se importan máximo 150 movimientos a la vez.",
        ),
    ] {
        assert_eq!(ana.no("POST", "import", body), (400, expected.into()));
    }

    luis.ok("POST", "import/undo", json!({ "ids": ids }));
    assert_eq!(ana.money(&bank).0, 1080);
    // Only what came from a file can be taken back this way.
    assert_eq!(
        ana.no("POST", "import/undo", json!({ "ids": [id(10)] })).0,
        400
    );
    ana.ok("POST", "import/undo", json!({ "ids": ids }));
    assert_eq!(ana.money(&bank).0, 1000);
}

#[test]
fn undoing_an_import_takes_back_what_went_to_the_pockets() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    let pocket = json!({ "id": id(20), "name": "Viaje", "description": "", "accountId": bank,
        "goalAmount": null, "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": 50 });
    ana.ok("POST", "pockets", pocket);
    let rows: Vec<Json> = [5, 7]
        .map(|amount| {
            let mut row = ana.movement(10, &bank, "Mercado", amount);
            row["copy"] = json!(0);
            row
        })
        .into();
    let ids = ana.ask("POST", "import", json!({ "rows": rows })).1["ids"].clone();
    // It was an income after all.
    let mut income = ana.movement(10, &bank, "Salario", 1000);
    income["id"] = ids[0].clone();
    let path = format!("transactions/{}", ids[0].as_str().unwrap());
    ana.ok("PUT", &path, income);
    assert_eq!(ana.money(&bank).1, 500);
    ana.ok("POST", "import/undo", json!({ "ids": ids }));
    assert_eq!(ana.money(&bank), (0, 0));
}
