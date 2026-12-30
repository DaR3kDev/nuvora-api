//! That nobody reaches what is somebody else's, in any of the routes of the documentation: a new
//! one is tried as soon as it is written there.

use crate::common::*;
use serde_json::{Map, Value as Json, json};

const DAY: &str = "2025-12-29";
const METHODS: [&str; 4] = ["get", "post", "put", "delete"];

/// The id of one of the records of `one_of_each.sql`.
fn record(name: &str, owner: &str) -> Option<String> {
    let letter = match name {
        "accountId" | "fromAccountId" => "a",
        "toAccountId" => "b",
        "categoryId" | "categoryIds" => "c",
        "salaryPartId" => "s",
        "fromPocketId" | "toPocketId" | "pocketId" => "p",
        "ids" => "import_",
        _ => return None,
    };
    Some(format!("{letter}{owner}"))
}

/// Something that the route accepts, with the records of `owner`.
fn body_of(spec: &Json, schema: &Json, name: &str, owner: &str, new_id: &str) -> Json {
    if let Some(place) = schema["$ref"].as_str() {
        let found = spec.pointer(&place[1..]).unwrap();
        return body_of(spec, found, name, owner, new_id);
    }
    if let Some(fields) = schema["properties"].as_object() {
        let fields = fields.iter().map(|(name, field)| {
            let value = body_of(spec, field, name, owner, new_id);
            (name.clone(), value)
        });
        return Json::Object(fields.collect::<Map<_, _>>());
    }
    if let Some(known) = schema["enum"].as_array() {
        // An income would need a category of its own.
        let expense = known.iter().find(|one| **one == "expense");
        return expense.unwrap_or(&known[0]).clone();
    }
    let kind = schema["type"]
        .as_array()
        .map_or(&schema["type"], |all| &all[0]);
    match kind.as_str().unwrap() {
        "array" => json!([body_of(spec, &schema["items"], name, owner, new_id)]),
        "integer" | "number" => json!(schema["minimum"].as_i64().unwrap_or(0).max(1)),
        "boolean" => json!(true),
        _ => match schema["format"].as_str() {
            Some("date") => json!("2026-01-05"),
            Some("uuid") => json!(new_id),
            _ if name == "icon" => json!("cart"),
            _ => json!(record(name, owner).unwrap_or("Algo".into())),
        },
    }
}

/// Everything that somebody can see of theirs.
fn everything(person: &User) -> Vec<Json> {
    let month = "month=2025-12";
    let paths = [
        "accounts".into(),
        "categories".into(),
        "recurring".into(),
        "pockets".into(),
        "debts".into(),
        "export".into(),
        format!("transactions?{month}"),
        format!("transfers?{month}"),
        format!("budgets?{month}"),
        format!("salary-plan?{month}"),
        format!("summary?{month}"),
        format!("history?{month}"),
        format!("streak?day={DAY}"),
    ];
    paths.iter().map(|path| person.get(path)).collect()
}

#[test]
fn no_route_reaches_what_is_of_somebody_else() {
    let server = Server::new();
    let spec = json_of(&server.send("GET", "/api/openapi.json", &[], ""));
    let ana = User::new(&server, "ana");
    let leo = User::new(&server, "leo");
    let records = include_str!("../fixtures/one_of_each.sql");
    let imported = "INSERT INTO transactions (id, type, amount, account_id, category_id, date, user_id)
        SELECT 'import_' || id, 'expense', 1, 'a' || id, 'c' || id, '2025-12-29', id FROM auth_users";
    let money = "UPDATE accounts SET initial_balance = 100000";
    for text in [records, imported, money] {
        server.db.0.borrow().execute_batch(text).unwrap();
    }
    let id_of = |person: &User| {
        let (session, _) = server.session(&person.cookie);
        session["user"]["id"].as_str().unwrap().to_owned()
    };
    let (hers, his) = (id_of(&ana), id_of(&leo));
    let device = ana.get("devices")[0]["id"].as_str().unwrap().to_owned();
    let before = everything(&ana);

    let (mut tried, mut count) = (0, 100);
    for (path, routes) in spec["paths"].as_object().unwrap() {
        if path.starts_with("/api/auth/") {
            continue;
        }
        let letter = match path.split('/').nth(2).unwrap() {
            "accounts" => "a",
            "categories" | "budgets" => "c",
            "transactions" => "t",
            "transfers" => "f",
            "recurring" => "r",
            "pockets" => "p",
            "debts" => "d",
            _ => "",
        };
        let place = if path.starts_with("/api/devices") {
            device.clone()
        } else {
            format!("{letter}{hers}")
        };
        let address = path
            .trim_start_matches("/api/")
            .replace("{id}", &place)
            .replace("{payment}", &format!("q{hers}"));
        let address = format!("{address}?month=2025-12&day={DAY}&from=2025-01-01");
        for method in METHODS {
            let route = &routes[method];
            if !route.is_object() {
                continue;
            }
            let name = format!("{method} {path}");
            let schema = &route["requestBody"]["content"]["application/json"]["schema"];
            let mut ask = |owner: &str| {
                count += 1;
                let body = if schema.is_null() {
                    Json::Null
                } else {
                    body_of(
                        &spec,
                        schema,
                        "",
                        owner,
                        &format!("00000000-0000-4000-8000-{count:012}"),
                    )
                };
                let uses = body.to_string().contains(owner);
                let (status, answer) = leo.ask(&method.to_uppercase(), &address, body);
                assert!(!answer.to_string().contains(&hers), "{name} {answer}");
                (status, uses, answer)
            };
            // With hers in the body.
            let (status, uses_hers, answer) = ask(&hers);
            if uses_hers {
                // Undoing says nothing of the ones that it did not find.
                let is_undo = path == "/api/import/undo";
                assert!(
                    is_undo || [400, 404].contains(&status),
                    "{name} {status} {answer}"
                );
                if !path.contains('{') {
                    // The same with his works, so that was not for something else.
                    let (status, _, answer) = ask(&his);
                    assert_eq!(status, 200, "{name} {answer}");
                }
            }
            if path.contains('{') {
                // What he sends is right, so what is wrong is of whom it is.
                let (status, _, answer) = ask(&his);
                assert_eq!(status, 404, "{name} {answer}");
            }
            tried += 1;
        }
    }
    assert!(tried > 50, "{tried}");
    assert_eq!(everything(&ana), before);
}
