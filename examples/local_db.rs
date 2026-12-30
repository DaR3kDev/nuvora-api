//! A database of this computer that is asked like Turso, to try the server without the real one:
//! `cargo run --example local_db -- file.sqlite 8126`

use std::time::{Duration, Instant};
use std::{collections::HashMap, env, sync::Mutex, thread};

use rusqlite::{Connection, types::Value as Sql};
use serde_json::{Value, json};
use tiny_http::{Response, Server};

/// The open transactions, each with its own connection and when it was last used, by the text that
/// finds them again.
type Streams = Mutex<HashMap<String, (Connection, Instant)>>;

/// Like Turso, which undoes the ones that nobody ends. Otherwise nobody else could write again.
const FORGOTTEN: Duration = Duration::from_secs(5);

const MIGRATIONS: [&str; 3] = [
    include_str!("../migrations/0001_initial_schema.sql"),
    include_str!("../migrations/0002_without_email.sql"),
    include_str!("../migrations/0003_less_personal_data.sql"),
];

/// Runs the migrations that the file does not have yet. It remembers how many in `user_version`.
fn update_tables(file: &str) {
    let db = Connection::open(file).expect("the file can be opened");
    let ask = |sql| -> i64 {
        db.query_row(sql, [], |row| row.get(0))
            .expect("it is a database")
    };
    let mut done = ask("PRAGMA user_version") as usize;
    // From before it was remembered, when there was only one.
    if done == 0 && ask("SELECT count(*) FROM sqlite_master") > 0 {
        done = 1;
    }
    for (place, migration) in MIGRATIONS.iter().enumerate().skip(done) {
        db.execute_batch(migration).expect("the tables are updated");
        db.execute_batch(&format!("PRAGMA user_version = {}", place + 1))
            .expect("it is remembered");
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [file, port] = args.as_slice() else {
        panic!("local_db <file> <port>")
    };
    update_tables(file);
    // Only this computer can ask.
    let server = Server::http(format!("127.0.0.1:{port}")).expect("the port is free");
    println!("http://127.0.0.1:{port}");
    let streams = Streams::default();
    thread::scope(|scope| {
        let streams = &streams;
        scope.spawn(move || {
            loop {
                thread::sleep(Duration::from_millis(500));
                let mut streams = streams.lock().unwrap();
                streams.retain(|_, (_, used)| used.elapsed() < FORGOTTEN);
            }
        });
        // Each one in its own thread: many can be waiting for the one that writes, which still has
        // to be heard to end.
        for (count, mut request) in server.incoming_requests().enumerate() {
            // Browsers always say from which page they ask, and the server never does. Otherwise any
            // page that is open in this computer could read and change it.
            if request
                .headers()
                .iter()
                .any(|one| one.field.equiv("Origin"))
            {
                let _ = request.respond(Response::from_string("").with_status_code(403));
                continue;
            }
            scope.spawn(move || {
                let mut text = String::new();
                let _ = request.as_reader().read_to_string(&mut text);
                let asked = serde_json::from_str(&text).unwrap_or_default();
                let answer = answer(file, streams, &asked, count.to_string());
                let _ = request.respond(Response::from_string(answer.to_string()));
            });
        }
    });
}

fn answer(file: &str, streams: &Streams, asked: &Value, next: String) -> Value {
    let db = match asked["baton"].as_str() {
        Some(baton) => match streams.lock().unwrap().remove(baton) {
            Some((db, _)) => db,
            None => {
                return json!({ "results": [{ "type": "error", "error": { "message": "The stream has expired" } }] });
            }
        },
        None => {
            let db = Connection::open(file).expect("the file opens");
            db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000")
                .expect("it is a database");
            db
        }
    };
    let (mut results, mut is_open) = (vec![], true);
    for request in asked["requests"].as_array().into_iter().flatten() {
        if request["type"] == "close" {
            is_open = false;
            results.push(json!({ "type": "ok", "response": { "type": "close" } }));
        } else {
            let result = run(&db, &request["batch"]["steps"]);
            results
                .push(json!({ "type": "ok", "response": { "type": "batch", "result": result } }));
        }
    }
    // Closing the connection undoes what was not saved.
    let baton = is_open.then(|| {
        let mut streams = streams.lock().unwrap();
        streams.insert(next.clone(), (db, Instant::now()));
        next
    });
    json!({ "baton": baton, "base_url": null, "results": results })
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
                Some("float") => Sql::Real(value["value"].as_f64().expect("a number")),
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
