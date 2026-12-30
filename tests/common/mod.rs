//! A server with a database in memory that has the real tables, and whoever talks to it.

// Not all the files use all of it.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};

use futures_executor::block_on;
use nuvora_api::db::{Database, Error, Row, Statement, Value};
use nuvora_api::http::{Request, Response};
use nuvora_api::{Context, handle};
use rusqlite::{Connection, types::Value as Sql};
use serde_json::{Value as Json, json};

pub const START: i64 = 1_767_000_000_000;
pub const MINUTE: i64 = 60_000;
pub const DAY: i64 = 24 * 60 * MINUTE;
pub const PASSWORD: &str = "caballo-verde-9";

pub struct Memory(pub RefCell<Connection>);

impl Database for Memory {
    /// Whether the transaction has begun.
    type Stream = bool;

    async fn step(
        &self,
        begun: &mut bool,
        statements: Vec<Statement>,
        end: bool,
    ) -> Result<Vec<Vec<Row>>, Error> {
        let db = self.0.borrow();
        if !std::mem::replace(begun, true) {
            db.execute_batch("BEGIN IMMEDIATE").map_err(fail)?;
        }
        let all = statements
            .into_iter()
            .map(|one| execute(&db, one))
            .collect();
        let last = match &all {
            Ok(_) if !end => return all,
            Ok(_) => "COMMIT",
            Err(_) => "ROLLBACK",
        };
        *begun = false;
        db.execute_batch(last).map_err(fail)?;
        all
    }

    async fn undo(&self, begun: bool) {
        if begun {
            self.0.borrow().execute_batch("ROLLBACK").unwrap();
        }
    }
}

pub fn execute(db: &Connection, Statement { sql, values }: Statement) -> Result<Vec<Row>, Error> {
    let mut prepared = db.prepare(&sql).map_err(fail)?;
    let columns = prepared.column_count();
    let values = values.into_iter().map(|value| match value {
        Value::Null => Sql::Null,
        Value::Integer(number) => Sql::Integer(number),
        Value::Real(number) => Sql::Real(number),
        Value::Text(text) => Sql::Text(text),
    });
    let rows = prepared.query_map(rusqlite::params_from_iter(values), |row| {
        (0..columns)
            .map(|place| {
                Ok(match row.get(place)? {
                    Sql::Null => Value::Null,
                    Sql::Integer(number) => Value::Integer(number),
                    Sql::Real(number) => Value::Real(number),
                    Sql::Text(text) => Value::Text(text),
                    other => panic!("{other:?}"),
                })
            })
            .collect::<rusqlite::Result<_>>()
            .map(Row)
    });
    rows.and_then(Iterator::collect).map_err(fail)
}

pub fn fail(error: rusqlite::Error) -> Error {
    Error(error.to_string())
}

/// A server and whoever talks to it.
pub struct Server {
    pub db: Memory,
    pub now: Cell<i64>,
    pub address: RefCell<String>,
}

impl Server {
    pub fn new() -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../schema.sql")).unwrap();
        db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        Self {
            db: Memory(RefCell::new(db)),
            now: Cell::new(START),
            address: RefCell::new("203.0.113.7".into()),
        }
    }

    pub fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Response {
        let mut all = vec![
            ("cf-connecting-ip".into(), self.address.borrow().clone()),
            ("user-agent".into(), "okhttp/5".into()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(name, value)| ((*name).into(), (*value).into())),
        );
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/api/auth/{path}")
        };
        let (path, query) = path.split_once('?').unwrap_or((&path, ""));
        let request = Request {
            method: method.into(),
            origin: "https://nuvora.test".into(),
            path: path.into(),
            query: query.into(),
            headers: all,
            body: body.into(),
        };
        block_on(handle(
            &request,
            &Context {
                db: &self.db,
                secret: "secreto",
                now: self.now.get(),
            },
        ))
    }

    pub fn post(&self, path: &str, body: Json) -> Response {
        self.send(
            "POST",
            path,
            &[
                ("content-type", "application/json"),
                ("expo-origin", "nuvora://"),
            ],
            &body.to_string(),
        )
    }

    pub fn sign_up(&self, name: &str) -> Response {
        self.post("sign-up/email", json!({ "name": name, "username": name, "email": format!("{name}@nuvora.invalid"), "password": PASSWORD }))
    }

    pub fn sign_in(&self, name: &str, password: &str) -> Response {
        self.post(
            "sign-in/username",
            json!({ "username": name, "password": password }),
        )
    }

    pub fn session(&self, cookie: &str) -> (Json, Response) {
        let answer = self.send("GET", "get-session", &[("cookie", cookie)], "");
        (serde_json::from_str(&answer.body).unwrap(), answer)
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.db
            .0
            .borrow()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }
}

pub fn header<'a>(answer: &'a Response, name: &str) -> Option<&'a str> {
    answer
        .headers
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.as_str())
}

pub fn cookie(answer: &Response) -> String {
    header(answer, "set-cookie")
        .expect("a cookie")
        .split(';')
        .next()
        .unwrap()
        .into()
}

pub fn code(answer: &Response) -> (u16, String) {
    let body: Json = serde_json::from_str(&answer.body).unwrap();
    (
        answer.status,
        body["code"].as_str().unwrap_or_default().into(),
    )
}

/// Someone signed in on a device.
impl Server {
    pub fn as_user(&self, cookie: &str, method: &str, path: &str, body: Json) -> Response {
        let headers = [
            ("content-type", "application/json"),
            ("expo-origin", "nuvora://"),
            ("cookie", cookie),
        ];
        self.send(method, path, &headers, &body.to_string())
    }
}

pub fn json_of(answer: &Response) -> Json {
    serde_json::from_str(&answer.body).unwrap()
}
