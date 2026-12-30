//! From signing up to signing out, with a database in memory that has the real tables.

use std::cell::{Cell, RefCell};

use futures_executor::block_on;
use nuvora_api::db::{Database, Error, Row, Statement, Value};
use nuvora_api::http::{Request, Response};
use nuvora_api::{Context, handle};
use rusqlite::{Connection, types::Value as Sql};
use serde_json::{Value as Json, json};

const START: i64 = 1_767_000_000_000;
const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const PASSWORD: &str = "caballo-verde-9";

struct Memory(RefCell<Connection>);

impl Database for Memory {
    async fn run(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>, Error> {
        let mut db = self.0.borrow_mut();
        let transaction = db.transaction().map_err(fail)?;
        let mut all = vec![];
        for Statement { sql, values } in statements {
            let mut prepared = transaction.prepare(sql).map_err(fail)?;
            let columns = prepared.column_count();
            let values = values.into_iter().map(|value| match value {
                Value::Null => Sql::Null,
                Value::Integer(number) => Sql::Integer(number),
                Value::Text(text) => Sql::Text(text),
            });
            let rows = prepared.query_map(rusqlite::params_from_iter(values), |row| {
                (0..columns)
                    .map(|place| {
                        Ok(match row.get(place)? {
                            Sql::Null => Value::Null,
                            Sql::Integer(number) => Value::Integer(number),
                            Sql::Text(text) => Value::Text(text),
                            other => panic!("{other:?}"),
                        })
                    })
                    .collect::<rusqlite::Result<_>>()
                    .map(Row)
            });
            all.push(rows.and_then(Iterator::collect).map_err(fail)?);
        }
        transaction.commit().map_err(fail)?;
        Ok(all)
    }
}

fn fail(error: rusqlite::Error) -> Error {
    Error(error.to_string())
}

/// A server and whoever talks to it.
struct Server {
    db: Memory,
    now: Cell<i64>,
    address: RefCell<String>,
}

impl Server {
    fn new() -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        Self {
            db: Memory(RefCell::new(db)),
            now: Cell::new(START),
            address: RefCell::new("203.0.113.7".into()),
        }
    }

    fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Response {
        let mut all = vec![
            ("cf-connecting-ip".into(), self.address.borrow().clone()),
            ("user-agent".into(), "okhttp/5".into()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(name, value)| ((*name).into(), (*value).into())),
        );
        let request = Request {
            method: method.into(),
            origin: "https://nuvora.test".into(),
            path: if path.starts_with('/') {
                path.into()
            } else {
                format!("/api/auth/{path}")
            },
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

    fn post(&self, path: &str, body: Json) -> Response {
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

    fn sign_up(&self, name: &str) -> Response {
        self.post("sign-up/email", json!({ "name": name, "username": name, "email": format!("{name}@nuvora.invalid"), "password": PASSWORD }))
    }

    fn sign_in(&self, name: &str, password: &str) -> Response {
        self.post(
            "sign-in/username",
            json!({ "username": name, "password": password }),
        )
    }

    fn session(&self, cookie: &str) -> (Json, Response) {
        let answer = self.send("GET", "get-session", &[("cookie", cookie)], "");
        (serde_json::from_str(&answer.body).unwrap(), answer)
    }

    fn count(&self, sql: &str) -> i64 {
        self.db
            .0
            .borrow()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }
}

fn header<'a>(answer: &'a Response, name: &str) -> Option<&'a str> {
    answer
        .headers
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.as_str())
}

fn cookie(answer: &Response) -> String {
    header(answer, "set-cookie")
        .expect("a cookie")
        .split(';')
        .next()
        .unwrap()
        .into()
}

fn code(answer: &Response) -> (u16, String) {
    let body: Json = serde_json::from_str(&answer.body).unwrap();
    (
        answer.status,
        body["code"].as_str().unwrap_or_default().into(),
    )
}

#[test]
fn signs_up_and_out() {
    let server = Server::new();
    let answer = server.sign_up("ana");
    assert_eq!(answer.status, 200, "{}", answer.body);
    let written = header(&answer, "set-cookie").unwrap();
    assert!(written.starts_with("__Secure-better-auth.session_token="));
    assert!(written.ends_with("; Max-Age=604800; Path=/; HttpOnly; Secure; SameSite=Lax"));
    assert_eq!(
        server.count("SELECT count(*) FROM categories WHERE user_id IS NOT NULL"),
        9
    );

    let cookie = cookie(&answer);
    let (seen, answer) = server.session(&cookie);
    assert_eq!(seen["user"]["username"], "ana");
    assert_eq!(seen["user"]["createdAt"], "2025-12-29T09:20:00.000Z");
    assert_eq!(seen["session"]["userAgent"], "okhttp/5");
    assert_eq!(header(&answer, "cache-control"), Some("no-store"));
    assert!(header(&answer, "set-cookie").is_none());

    let headers = [("cookie", cookie.as_str()), ("expo-origin", "nuvora://")];
    let answer = server.send("POST", "sign-out", &headers, "");
    assert!(header(&answer, "set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(server.session(&cookie).0, Json::Null);
    assert_eq!(server.count("SELECT count(*) FROM auth_sessions"), 0);
}

#[test]
fn only_the_first_one_keeps_the_records_without_owner() {
    let server = Server::new();
    server.db.0.borrow().execute_batch("INSERT INTO categories (id, name, type, icon) VALUES ('old', 'Vieja', 'expense', 'other')").unwrap();
    server.sign_up("ana");
    server.sign_up("luis");
    assert_eq!(server.count("SELECT count(*) FROM categories c JOIN auth_users u ON u.id = c.user_id WHERE u.username = 'ana'"), 1);
    assert_eq!(server.count("SELECT count(*) FROM categories c JOIN auth_users u ON u.id = c.user_id WHERE u.username = 'luis'"), 9);
}

#[test]
fn signs_in_without_minding_capitals_or_accents() {
    let server = Server::new();
    server.sign_up("jose");
    assert_eq!(server.sign_in(" José ", PASSWORD).status, 200);
    let by_email = server.post(
        "sign-in/email",
        json!({ "email": "JOSE@nuvora.invalid", "password": PASSWORD }),
    );
    assert_eq!(by_email.status, 200, "{}", by_email.body);
    // Nothing tells whether a user exists.
    let wrong = server.sign_in("jose", "otra-clave-9");
    let nobody = server.sign_in("nadie", "otra-clave-9");
    assert_eq!(code(&wrong), (401, "INVALID_USERNAME_OR_PASSWORD".into()));
    assert_eq!(wrong.body, nobody.body);
    assert!(header(&wrong, "set-cookie").is_none());
}

#[test]
fn does_not_accept_a_session_that_it_did_not_sign() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    let (name, value) = cookie.split_once('=').unwrap();
    let token = value.split('.').next().unwrap();
    for forged in [
        format!("{name}={token}"),
        format!("{name}={token}."),
        format!("{name}={token}.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA%3D"),
        format!("{name}=x{value}"),
        // Without the secure name it could come from another connection.
        cookie.replace("__Secure-", ""),
        "' OR 1=1 --".into(),
    ] {
        assert_eq!(server.session(&forged).0, Json::Null, "{forged}");
    }
    assert_ne!(server.session(&format!("other=1; {cookie}")).0, Json::Null);
}

#[test]
fn a_session_lasts_while_it_is_used() {
    let server = Server::new();
    let cookie = cookie(&server.sign_up("ana"));
    server.now.set(START + 6 * DAY);
    let (seen, answer) = server.session(&cookie);
    assert_eq!(seen["user"]["username"], "ana");
    assert!(header(&answer, "set-cookie").is_some());
    server.now.set(START + 12 * DAY);
    assert_ne!(server.session(&cookie).0, Json::Null);
    server.now.set(START + 19 * DAY + 1);
    let (seen, answer) = server.session(&cookie);
    assert_eq!(seen, Json::Null);
    assert!(header(&answer, "set-cookie").unwrap().contains("Max-Age=0"));
}

#[test]
fn stops_who_guesses_from_one_address() {
    let server = Server::new();
    server.sign_up("ana");
    for _ in 0..10 {
        assert_eq!(server.sign_in("ana", "no-es-esta-9").status, 401);
    }
    let answer = server.sign_in("ana", PASSWORD);
    assert_eq!(
        (answer.status, header(&answer, "x-retry-after")),
        (429, Some("300"))
    );
    // Going on does not make it longer.
    server.now.set(START + 4 * MINUTE);
    assert_eq!(
        header(&server.sign_in("ana", PASSWORD), "x-retry-after"),
        Some("60")
    );
    server.now.set(START + 5 * MINUTE);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
}

#[test]
fn stops_who_guesses_from_many_addresses_but_not_the_owner() {
    let server = Server::new();
    server.sign_up("ana");
    for place in 0..20 {
        *server.address.borrow_mut() = format!("198.51.100.{place}");
        assert_eq!(server.sign_in("ana", "no-es-esta-9").status, 401);
    }
    *server.address.borrow_mut() = "198.51.100.99".into();
    assert_eq!(
        code(&server.sign_in("ana", PASSWORD)),
        (429, "TOO_MANY_ATTEMPTS".into())
    );
    // From home, where they are already signed in.
    *server.address.borrow_mut() = "203.0.113.7".into();
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
    *server.address.borrow_mut() = "198.51.100.98".into();
    assert_eq!(server.sign_in("ana", "no-es-esta-9").status, 401);
}

#[test]
fn a_whole_home_is_one_address() {
    let server = Server::new();
    for place in 0..10 {
        *server.address.borrow_mut() = format!("2001:db8:1:2::{place}");
        assert_eq!(
            server
                .sign_in(&format!("nadie{place}"), "no-es-esta-9")
                .status,
            401
        );
    }
    *server.address.borrow_mut() = "2001:db8:1:2:ffff::1".into();
    assert_eq!(server.sign_in("nadie", "no-es-esta-9").status, 429);
    *server.address.borrow_mut() = "2001:db8:1:3::1".into();
    assert_eq!(server.sign_in("nadie", "no-es-esta-9").status, 401);
}

#[test]
fn says_why_an_account_was_not_created() {
    let server = Server::new();
    server.sign_up("ana");
    let ask = |username: &str, email: &str, password: &str| {
        code(&server.post(
            "sign-up/email",
            json!({ "name": "Ana", "username": username, "email": email, "password": password }),
        ))
    };
    assert_eq!(
        ask("ANA", "b@casa.co", PASSWORD),
        (400, "USERNAME_IS_ALREADY_TAKEN".into())
    );
    assert_eq!(
        ask("otra", "ana@nuvora.invalid", PASSWORD),
        (422, "USER_ALREADY_EXISTS_USE_ANOTHER_EMAIL".into())
    );
    assert_eq!(
        ask("otra", "b@casa.co", "clave2024"),
        (400, "COMMON_PASSWORD".into())
    );
    assert_eq!(
        ask("otra", "b@casa.co", "xk-9q"),
        (400, "PASSWORD_TOO_SHORT".into())
    );
    assert_eq!(
        ask("otra", "b@casa.co", &"xk-9q".repeat(30)),
        (400, "PASSWORD_TOO_LONG".into())
    );
    assert_eq!(
        ask("o", "b@casa.co", PASSWORD),
        (400, "USERNAME_TOO_SHORT".into())
    );
    assert_eq!(
        ask("con espacio", "b@casa.co", PASSWORD),
        (400, "INVALID_USERNAME".into())
    );
    assert_eq!(ask("otra", "casa", PASSWORD), (400, "INVALID_EMAIL".into()));
    assert_eq!(server.count("SELECT count(*) FROM auth_users"), 1);
}

#[test]
fn another_page_cannot_write() {
    let server = Server::new();
    let json = ("content-type", "application/json");
    let body = json!({ "username": "ana", "password": PASSWORD }).to_string();
    let send = |headers: &[(&str, &str)]| {
        server
            .send("POST", "sign-in/username", headers, &body)
            .status
    };
    assert_eq!(send(&[json, ("origin", "https://otra.test")]), 403);
    assert_eq!(send(&[json, ("origin", "null")]), 403);
    assert_eq!(send(&[json, ("cookie", "a=b")]), 403);
    assert_eq!(
        send(&[
            ("content-type", "text/plain"),
            ("origin", "https://nuvora.test")
        ]),
        415
    );
    assert_eq!(send(&[json, ("origin", "https://nuvora.test")]), 401);
    assert_eq!(server.send("GET", "sign-in/username", &[], "").status, 404);
    assert_eq!(
        server
            .post(
                "sign-in/username",
                json!({ "username": ["ana"], "password": 1 })
            )
            .status,
        400
    );
}

/// Someone signed in on a device.
impl Server {
    fn as_user(&self, cookie: &str, method: &str, path: &str, body: Json) -> Response {
        let headers = [
            ("content-type", "application/json"),
            ("expo-origin", "nuvora://"),
            ("cookie", cookie),
        ];
        self.send(method, path, &headers, &body.to_string())
    }
}

fn json_of(answer: &Response) -> Json {
    serde_json::from_str(&answer.body).unwrap()
}

#[test]
fn changes_only_what_was_sent() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let change = |body| code(&server.as_user(&ana, "POST", "update-user", body));
    let ok = (200, String::new());
    assert_eq!(
        change(json!({ "name": "Ana María", "image": "symbol:fox" })),
        ok
    );
    assert_eq!(change(json!({ "username": "Ána.M", "monthStart": 15 })), ok);
    let user = &server.session(&ana).0["user"];
    assert_eq!(
        [&user["name"], &user["username"], &user["image"]],
        ["Ana María", "ana.m", "symbol:fox"]
    );
    assert_eq!(user["monthStart"], 15);
    // Back to the initial.
    assert_eq!(change(json!({ "image": null })), ok);
    assert_eq!(server.session(&ana).0["user"]["image"], Json::Null);
    assert_eq!(server.session(&ana).0["user"]["name"], "Ana María");
    // Their own name is not taken.
    assert_eq!(change(json!({ "username": "ana.m" })), ok);

    server.sign_up("luis");
    for (body, expected) in [
        (json!({ "username": "LUIS" }), "USERNAME_IS_ALREADY_TAKEN"),
        (json!({ "username": "" }), "USERNAME_TOO_SHORT"),
        (json!({ "name": " " }), "INVALID_USER"),
        (
            json!({ "image": "https://otra.test/a.png" }),
            "INVALID_USER",
        ),
        (json!({ "image": "symbol:nada" }), "INVALID_USER"),
        (json!({ "monthStart": 32 }), "VALIDATION_ERROR"),
        (json!({ "email": "a@casa.co" }), "EMAIL_CAN_NOT_BE_UPDATED"),
        (json!({ "emailVerified": true }), "NO_CHANGES"),
    ] {
        assert_eq!(change(body.clone()), (400, expected.into()), "{body}");
    }
    let nobody = server.post("update-user", json!({ "name": "x" }));
    assert_eq!(code(&nobody), (401, "UNAUTHORIZED".into()));
}

#[test]
fn a_new_password_closes_the_other_devices() {
    let server = Server::new();
    let phone = cookie(&server.sign_up("ana"));
    let laptop = cookie(&server.sign_in("ana", PASSWORD));
    let luis = cookie(&server.sign_up("luis"));
    let change = |current: &str, next: &str| {
        let body =
            json!({ "currentPassword": current, "newPassword": next, "revokeOtherSessions": true });
        server.as_user(&phone, "POST", "change-password", body)
    };
    assert_eq!(
        code(&change("no-es-esta", "otra-clave-9")),
        (400, "INVALID_PASSWORD".into())
    );
    assert_eq!(
        code(&change(PASSWORD, "clave2024")),
        (400, "COMMON_PASSWORD".into())
    );
    assert_ne!(server.session(&laptop).0, Json::Null);

    let answer = change(PASSWORD, "otra-clave-9");
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_ne!(server.session(&cookie(&answer)).0, Json::Null);
    for closed in [&phone, &laptop] {
        assert_eq!(server.session(closed).0, Json::Null);
    }
    assert_ne!(server.session(&luis).0, Json::Null);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 401);
    assert_eq!(server.sign_in("ana", "otra-clave-9").status, 200);
    assert_eq!(server.sign_in("luis", PASSWORD).status, 200);
}

#[test]
fn a_phone_left_open_is_not_enough_to_guess_the_password() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let ask = |password: &str| {
        server
            .as_user(
                &ana,
                "POST",
                "recovery-code",
                json!({ "password": password }),
            )
            .status
    };
    for _ in 0..10 {
        assert_eq!(ask("no-es-esta"), 400);
    }
    assert_eq!(ask(PASSWORD), 429);
}

#[test]
fn a_recovery_code_works_once() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let answer = server.as_user(
        &ana,
        "POST",
        "recovery-code",
        json!({ "password": PASSWORD }),
    );
    let first = json_of(&answer)["code"].as_str().unwrap().to_owned();
    // Only its hash is saved.
    let saved = format!("SELECT count(*) FROM auth_recovery_codes WHERE hash LIKE '%{first}%'");
    assert_eq!(server.count(&saved), 0);

    let recover = |user: &str, code: &str, password: &str| {
        let body = json!({ "user": user, "code": code, "password": password });
        server.post("sign-in/recovery", body)
    };
    let wrong = "0000-0000-0000-0000";
    for answer in [
        recover("ana", wrong, "otra-clave-9"),
        recover("nadie", &first, "otra-clave-9"),
    ] {
        assert_eq!(code(&answer), (401, "INVALID_RECOVERY_CODE".into()));
    }
    assert_eq!(recover("ana", "123", "otra-clave-9").status, 400);
    assert_eq!(
        code(&recover("ana", &first, "clave2024")),
        (400, "COMMON_PASSWORD".into())
    );
    assert_ne!(server.session(&ana).0, Json::Null);

    let answer = recover(
        " Ana ",
        &first.to_lowercase().replace('-', ""),
        "otra-clave-9",
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    let next = json_of(&answer)["code"].as_str().unwrap().to_owned();
    assert_ne!(next, first);
    assert_ne!(server.session(&cookie(&answer)).0, Json::Null);
    assert_eq!(server.session(&ana).0, Json::Null);
    assert_eq!(server.count("SELECT count(*) FROM auth_sessions"), 1);
    assert_eq!(server.sign_in("ana", "otra-clave-9").status, 200);

    assert_eq!(recover("ana", &first, "tercera-clave-9").status, 401);
    assert_eq!(
        recover("ana@nuvora.invalid", &next, "tercera-clave-9").status,
        200
    );
}

/// Two requests with the same code: both find it, and then one is faster.
#[test]
fn a_code_used_twice_at_once_changes_the_password_once() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let answer = server.as_user(
        &ana,
        "POST",
        "recovery-code",
        json!({ "password": PASSWORD }),
    );
    let used = json_of(&answer)["code"].as_str().unwrap().to_owned();
    // Between the two trips of the slow one, the code changes.
    server
        .db
        .0
        .borrow()
        .execute_batch(
            "CREATE TRIGGER faster BEFORE UPDATE OF hash ON auth_recovery_codes WHEN OLD.hash <> 'taken'
             BEGIN UPDATE auth_recovery_codes SET hash = 'taken' WHERE user_id = OLD.user_id; SELECT RAISE(IGNORE); END",
        )
        .unwrap();
    let body = json!({ "user": "ana", "code": used, "password": "otra-clave-9" });
    assert_eq!(server.post("sign-in/recovery", body).status, 401);
    assert_ne!(server.session(&ana).0, Json::Null);
    assert_eq!(server.count("SELECT count(*) FROM auth_sessions"), 1);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 200);
}

#[test]
fn closes_devices_of_its_own_user_only() {
    let server = Server::new();
    let phone = cookie(&server.sign_up("ana"));
    let laptop = cookie(&server.sign_in("ana", PASSWORD));
    let luis = cookie(&server.sign_up("luis"));
    // As the app of version 2 asks: without saying where from.
    let ask = |cookie: &str, method: &str, id: &str| {
        let path = format!("/api/devices{id}");
        server.send(method, &path, &[("cookie", cookie)], "")
    };
    let list = json_of(&ask(&phone, "GET", ""));
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["current"], true);
    assert_eq!(
        list[1],
        json!({ "id": list[1]["id"], "name": "App en Android", "isApp": true, "current": false, "since": START, "lastUsed": START })
    );
    let here = format!("/{}", list[0]["id"].as_str().unwrap());
    let other = format!("/{}", list[1]["id"].as_str().unwrap());

    assert_eq!(ask(&luis, "DELETE", &other).status, 404);
    assert_ne!(server.session(&laptop).0, Json::Null);
    assert_eq!(ask(&phone, "DELETE", &here).status, 400);
    assert_eq!(ask(&phone, "DELETE", &other).status, 200);
    assert_eq!(server.session(&laptop).0, Json::Null);
    assert_eq!(ask(&laptop, "GET", "").status, 401);
    assert_eq!(ask(&laptop, "DELETE", "").status, 401);
    assert_eq!(ask(&laptop, "DELETE", &here).status, 401);

    let tablet = cookie(&server.sign_in("ana", PASSWORD));
    assert_eq!(ask(&phone, "DELETE", "").status, 200);
    assert_eq!(server.session(&tablet).0, Json::Null);
    for open in [&phone, &luis] {
        assert_ne!(server.session(open).0, Json::Null);
    }
    let elsewhere = [("cookie", phone.as_str()), ("origin", "https://otra.test")];
    let answer = server.send("DELETE", "/api/devices", &elsewhere, "");
    assert_eq!(answer.status, 403);
}

#[test]
fn deletes_everything_of_one_user_and_nothing_of_another() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let luis = cookie(&server.sign_up("luis"));
    for cookie in [&ana, &luis] {
        server.as_user(
            cookie,
            "POST",
            "recovery-code",
            json!({ "password": PASSWORD }),
        );
    }
    // One record of each kind for both, all pointing to each other.
    server
        .db
        .0
        .borrow()
        .execute_batch(include_str!("one_of_each.sql"))
        .unwrap();
    let tables: Vec<String> = {
        let db = server.db.0.borrow();
        let mut query = db
            .prepare("SELECT m.name FROM sqlite_schema m, pragma_table_info(m.name) c WHERE m.type = 'table' AND c.name = 'user_id'")
            .unwrap();
        query
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let owned = |name: &str| {
        let count = |table: &String| {
            server.count(&format!("SELECT count(*) FROM {table} WHERE user_id IN (SELECT id FROM auth_users WHERE username = '{name}')"))
        };
        tables.iter().map(count).collect::<Vec<_>>()
    };
    let before = owned("luis");
    // A table that is added later has to be here too.
    assert!(
        before.iter().all(|count| *count > 0),
        "{tables:?} {before:?}"
    );
    assert_eq!(owned("ana"), before);

    let delete = |password: &str| {
        server.as_user(&ana, "POST", "delete-user", json!({ "password": password }))
    };
    assert_eq!(delete("no-es-esta").status, 400);
    let nothing = server.as_user(&ana, "POST", "delete-user", json!({}));
    assert_eq!(nothing.status, 400);
    assert_eq!(owned("ana"), before);

    let answer = delete(PASSWORD);
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(server.count("SELECT count(*) FROM auth_users"), 1);
    assert_eq!(owned("luis"), before);
    for (table, count) in tables.iter().zip(&before) {
        assert_eq!(
            server.count(&format!("SELECT count(*) FROM {table}")),
            *count,
            "{table}"
        );
    }
    assert_eq!(server.session(&ana).0, Json::Null);
    assert_eq!(server.sign_in("ana", PASSWORD).status, 401);
}
