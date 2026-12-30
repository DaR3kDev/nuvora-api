//! That the documentation says what the server really does: a person uses all of it, and each
//! request and answer is compared with what is written.

use std::cell::RefCell;
use std::collections::BTreeSet;

use crate::common::*;
use serde_json::{Value as Json, json};

/// What a value has that its description does not say, or the other way around.
fn check(spec: &Json, schema: &Json, value: &Json, place: &str) -> Result<(), String> {
    if let Some(name) = schema["$ref"].as_str() {
        let found = spec
            .pointer(&name[1..])
            .ok_or(format!("{name} is not there"))?;
        return check(spec, found, value, place);
    }
    if let Some(options) = schema["oneOf"].as_array() {
        let results: Vec<_> = options
            .iter()
            .map(|one| check(spec, one, value, place))
            .collect();
        let is_one = results.iter().any(Result::is_ok);
        return if is_one {
            Ok(())
        } else {
            results.into_iter().next_back().unwrap()
        };
    }
    let kinds = match &schema["type"] {
        Json::Array(all) => all.clone(),
        one => vec![one.clone()],
    };
    let is_right = kinds.iter().any(|kind| match kind.as_str().unwrap() {
        "null" => value.is_null(),
        "string" => value.is_string(),
        "integer" => value.is_i64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        other => panic!("{other} is not known"),
    });
    if !is_right {
        return Err(format!("{place} is {value}, not {kinds:?}"));
    }
    if schema["enum"]
        .as_array()
        .is_some_and(|known| !known.contains(value))
    {
        return Err(format!("{place} cannot be {value}"));
    }
    for one in value.as_array().into_iter().flatten() {
        check(spec, &schema["items"], one, &format!("{place}[]"))?;
    }
    if let Some(fields) = value.as_object() {
        for (name, value) in fields {
            let known = schema["properties"]
                .get(name)
                .ok_or(format!("{place}.{name} is not written"))?;
            check(spec, known, value, &format!("{place}.{name}"))?;
        }
        for name in schema["required"].as_array().into_iter().flatten() {
            if !fields.contains_key(name.as_str().unwrap()) {
                return Err(format!("{place}.{name} is missing"));
            }
        }
    }
    Ok(())
}

fn description() -> Json {
    let answer = Server::new().send("GET", "/api/openapi.json", &[], "");
    json_of(&answer)
}

fn operations(spec: &Json) -> BTreeSet<String> {
    let paths = spec["paths"].as_object().unwrap().iter();
    paths
        .flat_map(|(path, methods)| {
            let methods = methods.as_object().unwrap().keys();
            methods.map(move |method| format!("{} {path}", method.to_uppercase()))
        })
        .collect()
}

#[test]
fn every_route_is_written() {
    let router = include_str!("../../src/bootstrap/routes.rs");
    // All but the two of the documentation itself.
    let count: usize = ["get(", "post(", "put(", "delete("]
        .iter()
        .map(|method| router.matches(method).count())
        .sum();
    assert_eq!(count - 2, operations(&description()).len());
}

#[test]
fn the_page_only_runs_the_scalar_it_knows() {
    let page = Server::new().send("GET", "/api/docs", &[], "");
    assert!(
        header(&page, "content-type")
            .unwrap()
            .starts_with("text/html")
    );
    assert!(page.body.contains("integrity=\"sha384-"));
    assert!(page.body.contains("data-url=\"/api/openapi.json\""));
}

#[test]
fn the_server_does_what_is_written() {
    let spec = description();
    let server = Server::new();
    let cookie = RefCell::new(String::new());
    let seen = RefCell::new(BTreeSet::new());
    // `path` as it is written, and what goes in each of its braces.
    let ask = |method: &str, path: &str, ids: &[&str], query: &str, body: Json| -> Json {
        let name = format!("{method} {path}");
        let operation = &spec["paths"][path][method.to_lowercase()];
        assert!(operation.is_object(), "{name} is not written");
        if body.is_null() {
            assert!(operation["requestBody"].is_null(), "{name} needs a body");
        } else {
            let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
            check(&spec, schema, &body, "body").unwrap_or_else(|error| panic!("{name}: {error}"));
        }
        let mut parts = path.split(['{', '}']);
        let mut address: String = parts.next().unwrap().into();
        for id in ids {
            parts.next();
            address = address + id + parts.next().unwrap_or_default();
        }
        let answer = server.as_user(
            &cookie.borrow(),
            method,
            &format!("{address}?{query}"),
            body,
        );
        assert_eq!(answer.status, 200, "{name} {}", answer.body);
        if let Some(new) = header(&answer, "set-cookie") {
            *cookie.borrow_mut() = new.split(';').next().unwrap().into();
        }
        let answer = json_of(&answer);
        let schema = &operation["responses"]["200"]["content"]["application/json"]["schema"];
        check(&spec, schema, &answer, "answer").unwrap_or_else(|error| panic!("{name}: {error}"));
        seen.borrow_mut().insert(name);
        answer
    };
    let get = |path: &str, ids: &[&str], query: &str| ask("GET", path, ids, query, Json::Null);
    let remove = |path: &str, ids: &[&str]| ask("DELETE", path, ids, "", Json::Null);
    let post = |path: &str, body: Json| ask("POST", path, &[], "", body);
    let put = |path: &str, id: &str, body: Json| ask("PUT", path, &[id], "", body);
    let without_id = |body: &Json| {
        let mut body = body.clone();
        body.as_object_mut().unwrap().remove("id");
        body
    };
    let ids: Vec<String> = (0..60).map(id).collect();
    let (month, today) = ("month=2025-12", "2025-12-29");

    get("/api/auth/ok", &[], "");
    get("/api/auth/get-session", &[], "");
    let who = json!({ "name": "Ana", "username": "ana", "password": PASSWORD });
    post("/api/auth/sign-up/email", who);
    let by_name = json!({ "username": "ana", "password": PASSWORD });
    post("/api/auth/sign-in/username", by_name.clone());
    get("/api/auth/get-session", &[], "");
    post(
        "/api/auth/update-user",
        json!({ "name": "Ana M", "image": "symbol:fox", "monthStart": 5 }),
    );
    let code = post("/api/auth/recovery-code", json!({ "password": PASSWORD }))["code"].clone();
    post(
        "/api/auth/sign-in/recovery",
        json!({ "user": "ana", "code": code, "password": PASSWORD }),
    );
    let change = json!({ "currentPassword": PASSWORD, "newPassword": PASSWORD, "revokeOtherSessions": true });
    post("/api/auth/change-password", change);

    let account = |place: usize, name: &str, kind: &str| json!({ "id": ids[place], "name": name, "type": kind, "initialBalance": 100_000 });
    post("/api/accounts", account(1, "Banco", "bank"));
    post("/api/accounts", account(2, "Efectivo", "cash"));
    let mut card = account(3, "Tarjeta", "card");
    for (name, value) in [
        ("creditLimit", 500_000),
        ("cutoffDay", 15),
        ("paymentDay", 28),
    ] {
        card[name] = json!(value);
    }
    post("/api/accounts", card.clone());
    put("/api/accounts/{id}", &ids[3], without_id(&card));
    put(
        "/api/accounts/{id}/status",
        &ids[2],
        json!({ "archived": false }),
    );
    get("/api/accounts", &[], "");
    get("/api/accounts/{id}", &[&ids[1]], "");
    get("/api/accounts/{id}/card", &[&ids[3]], "");
    get("/api/accounts/{id}/card", &[&ids[1]], "");

    let category = json!({ "id": ids[4], "name": "Libros", "type": "expense", "icon": "books" });
    post("/api/categories", category.clone());
    put("/api/categories/{id}", &ids[4], without_id(&category));
    get("/api/categories/{id}", &[&ids[4]], "");
    let categories = get("/api/categories", &[], "");
    let salary = categories
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["name"] == "Salario")
        .unwrap();

    let pocket = |place: usize, name: &str| {
        json!({
            "id": ids[place], "name": name, "description": "", "accountId": ids[1], "goalAmount": 90_000,
            "deadline": "2026-12-31", "autoAmount": 100, "autoDay": 28, "incomePercent": 10.5
        })
    };
    post("/api/pockets", pocket(5, "Viaje"));
    post("/api/pockets", pocket(6, "Casa"));
    put(
        "/api/pockets/{id}",
        &ids[6],
        without_id(&pocket(6, "Casa nueva")),
    );
    put(
        "/api/pockets/{id}/status",
        &ids[6],
        json!({ "status": "paused" }),
    );
    let deposit =
        json!({ "id": ids[7], "type": "deposit", "amount": 500, "toPocketId": ids[5], "note": "" });
    post("/api/pocket-movements", deposit);
    get("/api/pockets", &[], "");
    get("/api/pockets/{id}", &[&ids[5]], "");

    let movement = |place: usize, kind: &str, category: &Json, amount: i64| {
        json!({
            "id": ids[place], "type": kind, "amount": amount, "accountId": ids[1], "categoryId": category,
            "date": today, "note": "Una nota"
        })
    };
    let expense = movement(8, "expense", &category["id"], 300);
    post("/api/transactions", expense.clone());
    put("/api/transactions/{id}", &ids[8], without_id(&expense));
    post(
        "/api/transactions",
        movement(9, "income", &salary["id"], 9000),
    );
    get("/api/pockets/{id}/movements", &[&ids[5]], "");
    get("/api/transactions", &[], month);
    get("/api/transactions/{id}", &[&ids[8]], "");

    let transfer = json!({
        "id": ids[10], "amount": 50, "fromAccountId": ids[1], "toAccountId": ids[2], "date": today, "note": "Una nota"
    });
    post("/api/transfers", transfer.clone());
    put("/api/transfers/{id}", &ids[10], without_id(&transfer));
    get("/api/transfers", &[], month);
    get("/api/transfers/{id}", &[&ids[10]], "");
    let found = get("/api/transactions/search", &[], "text=nota");
    assert_eq!(
        (
            found["count"].clone(),
            found["transfers"].as_array().unwrap().len()
        ),
        (json!(2), 1)
    );

    let mut row = without_id(&movement(0, "expense", &category["id"], 70));
    row["copy"] = json!(0);
    let imported = post("/api/import", json!({ "rows": [row] }));
    post("/api/import/undo", imported);

    let mut repeated = movement(11, "expense", &category["id"], 20);
    repeated["frequency"] = json!("monthly");
    repeated["active"] = json!(true);
    post("/api/recurring", repeated.clone());
    let rule = get("/api/recurring/{id}", &[&ids[11]], "");
    repeated["date"] = rule["date"].clone();
    put("/api/recurring/{id}", &ids[11], without_id(&repeated));
    get("/api/recurring", &[], "");
    post_nothing(&ask, "/api/pocket-schedule");

    let debt = json!({
        "id": ids[12], "kind": "lent", "person": "Luis", "amount": 1000, "accountId": null, "date": today,
        "dueDate": "2026-01-15", "note": ""
    });
    post("/api/debts", debt.clone());
    put("/api/debts/{id}", &ids[12], without_id(&debt));
    let payment = json!({ "id": ids[13], "amount": 400, "accountId": ids[1], "date": today });
    ask(
        "POST",
        "/api/debts/{id}/payments",
        &[&ids[12]],
        "",
        payment.clone(),
    );
    ask(
        "PUT",
        "/api/debts/{id}/payments/{payment}",
        &[&ids[12], &ids[13]],
        "",
        without_id(&payment),
    );
    get("/api/debts", &[], "");

    put("/api/budgets/{id}", &ids[4], json!({ "limit": 1000 }));
    get("/api/budgets", &[], month);
    get("/api/salary-plan", &[], month);
    let plan = json!({ "salary": null, "parts": [
        { "id": ids[14], "name": "Gastos", "percent": 60.5, "kind": "spend", "categoryIds": [ids[4]], "pocketId": null },
        { "id": ids[15], "name": "Ahorro", "percent": 20, "kind": "save", "categoryIds": [], "pocketId": ids[5] },
    ] });
    ask("PUT", "/api/salary-plan", &[], "", plan);
    get("/api/salary-plan", &[], month);
    for path in ["/api/summary", "/api/history"] {
        get(path, &[], month);
    }
    get("/api/export", &[], "");
    get("/api/streak", &[], &format!("day={today}"));
    post("/api/streak", json!({ "date": today }));

    remove("/api/salary-plan", &[]);
    remove("/api/budgets/{id}", &[&ids[4]]);
    remove("/api/debts/{id}/payments/{payment}", &[&ids[12], &ids[13]]);
    remove("/api/debts/{id}", &[&ids[12]]);
    remove("/api/recurring/{id}", &[&ids[11]]);
    remove("/api/transfers/{id}", &[&ids[10]]);
    remove("/api/transactions/{id}", &[&ids[8]]);
    remove("/api/pockets/{id}", &[&ids[6]]);
    remove("/api/accounts/{id}", &[&ids[2]]);
    let unused = json!({ "id": ids[16], "name": "Sin uso", "type": "expense", "icon": "other" });
    post("/api/categories", unused);
    remove("/api/categories/{id}", &[&ids[16]]);

    // From another device.
    server.sign_in("ana", PASSWORD);
    let devices = get("/api/devices", &[], "");
    let other = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["current"] == false)
        .unwrap();
    remove("/api/devices/{id}", &[other["id"].as_str().unwrap()]);
    remove("/api/devices", &[]);
    post_nothing(&ask, "/api/auth/sign-out");
    post("/api/auth/sign-in/username", by_name);
    post("/api/auth/delete-user", json!({ "password": PASSWORD }));

    let missing: Vec<_> = operations(&spec)
        .difference(&seen.borrow())
        .cloned()
        .collect();
    assert!(missing.is_empty(), "Nobody tried {missing:?}");
}

fn post_nothing(ask: &impl Fn(&str, &str, &[&str], &str, Json) -> Json, path: &str) -> Json {
    ask("POST", path, &[], "", Json::Null)
}
