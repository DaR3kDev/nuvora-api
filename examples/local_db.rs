//! A database of this computer that is asked like Turso, to try the server without the real one:
//! `cargo run --example local_db -- file.sqlite 8126`

use std::{cell::RefCell, env};

use rusqlite::{Connection, types::Value as Sql};
use serde_json::{Value, json};
use tiny_http::{Response, Server};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [file, port] = args.as_slice() else {
        panic!("local_db <file> <port>")
    };
    let db = RefCell::new(Connection::open(file).expect("the file opens"));
    db.borrow()
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000")
        .expect("it is a database");
    // Only this computer can ask.
    let server = Server::http(format!("127.0.0.1:{port}")).expect("the port is free");
    println!("http://127.0.0.1:{port}");
    for mut request in server.incoming_requests() {
        let mut text = String::new();
        let _ = request.as_reader().read_to_string(&mut text);
        let asked: Value = serde_json::from_str(&text).unwrap_or_default();
        let result = run(&db.borrow(), &asked["requests"][0]["batch"]["steps"]);
        let answer = json!({ "results": [{ "type": "ok", "response": { "type": "batch", "result": result } }] });
        let _ = request.respond(Response::from_string(answer.to_string()));
    }
}

fn is_met(condition: &Value, results: &[Value]) -> bool {
    match condition["type"].as_str() {
        None => true,
        Some("ok") => condition["step"]
            .as_u64()
            .is_some_and(|step| !results[step as usize].is_null()),
        Some("not") => !is_met(&condition["cond"], results),
        Some(other) => panic!("{other} is not known"),
    }
}

fn run(db: &Connection, steps: &Value) -> Value {
    let (mut results, mut errors) = (vec![], vec![]);
    for step in steps.as_array().into_iter().flatten() {
        let (result, error) =
            match is_met(&step["condition"], &results).then(|| execute(db, &step["stmt"])) {
                None => (Value::Null, Value::Null),
                Some(Ok(rows)) => (json!({ "rows": rows }), Value::Null),
                Some(Err(reason)) => (Value::Null, json!({ "message": reason.to_string() })),
            };
        results.push(result);
        errors.push(error);
    }
    json!({ "step_results": results, "step_errors": errors })
}

fn execute(db: &Connection, statement: &Value) -> rusqlite::Result<Vec<Vec<Value>>> {
    let mut prepared = db.prepare(statement["sql"].as_str().unwrap_or_default())?;
    let values =
        statement["args"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|value| match value["type"].as_str() {
                Some("integer") => Sql::Integer(
                    value["value"]
                        .as_str()
                        .and_then(|text| text.parse().ok())
                        .expect("a number"),
                ),
                Some("text") => Sql::Text(value["value"].as_str().expect("a text").into()),
                _ => Sql::Null,
            });
    let columns = prepared.column_count();
    let mut rows = prepared.query(rusqlite::params_from_iter(values))?;
    let mut all = vec![];
    while let Some(row) = rows.next()? {
        all.push(
            (0..columns)
                .map(|place| {
                    Ok(match row.get(place)? {
                        Sql::Null => json!({ "type": "null" }),
                        Sql::Integer(number) => {
                            json!({ "type": "integer", "value": number.to_string() })
                        }
                        Sql::Real(number) => json!({ "type": "float", "value": number }),
                        Sql::Text(text) => json!({ "type": "text", "value": text }),
                        Sql::Blob(_) => panic!("there are no blobs"),
                    })
                })
                .collect::<rusqlite::Result<_>>()?,
        );
    }
    Ok(all)
}
