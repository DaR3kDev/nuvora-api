//! Many requests at the same time: each thread is another copy of the server, with its own
//! connection to the same database, as in Cloudflare.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Barrier;
use std::thread;
use std::time::Duration;

use nuvora_api::database::{Database, Error, Row, Statement};
use rusqlite::Connection;
use serde_json::{Value as Json, json};

use crate::common::{MIGRATIONS, Memory, PASSWORD, Server, User, cookie, id, json_of};

const COPIES: usize = 8;

/// A database in a file that is removed at the end.
struct Shared(PathBuf);

impl Shared {
    fn new(name: &str) -> Self {
        let file = format!("nuvora-{name}-{}.sqlite", std::process::id());
        let shared = Self(std::env::temp_dir().join(file));
        shared.remove();
        let db = shared.open();
        db.execute_batch("PRAGMA journal_mode = WAL").unwrap();
        for migration in MIGRATIONS {
            db.execute_batch(migration).unwrap();
        }
        shared
    }

    fn open(&self) -> Connection {
        let db = Connection::open(&self.0).unwrap();
        db.busy_timeout(Duration::from_secs(30)).unwrap();
        db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        db
    }

    fn server(&self) -> Server {
        Server::over(self.open())
    }

    fn remove(&self) {
        for end in ["", "-wal", "-shm"] {
            let mut file = self.0.clone().into_os_string();
            file.push(end);
            let _ = std::fs::remove_file(file);
        }
    }

    /// Each copy does its part when all of them are ready. Gives the status of each one.
    fn at_once(&self, work: impl Fn(&Server, usize) -> u16 + Sync) -> Vec<u16> {
        let ready = Barrier::new(COPIES);
        thread::scope(|scope| {
            let copies: Vec<_> = (0..COPIES)
                .map(|copy| {
                    let (ready, work) = (&ready, &work);
                    scope.spawn(move || {
                        let server = self.server();
                        ready.wait();
                        work(&server, copy)
                    })
                })
                .collect();
            copies.into_iter().map(|one| one.join().unwrap()).collect()
        })
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.remove();
    }
}

fn count(all: &[u16], status: u16) -> usize {
    all.iter().filter(|one| **one == status).count()
}

fn pocket(number: u8, account: &str, percent: i64) -> Json {
    json!({ "id": id(number), "name": "Viaje", "description": "", "accountId": account, "goalAmount": null,
        "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": percent })
}

#[test]
fn money_is_not_used_twice() {
    let shared = Shared::new("money");
    let server = shared.server();
    let ana = User::new(&server, "ana");
    let (bank, other) = (ana.account(1, "Banco", 500), ana.account(2, "Otra", 0));
    ana.ok("POST", "pockets", pocket(3, &bank, 0));
    let ask = |server: &Server, path: &str, body: Json| {
        server.as_user(&ana.cookie, "POST", path, body).status
    };

    // There is enough for five.
    let deposit = |server: &Server, copy: usize| {
        let body = json!({ "id": id(10 + copy as u8), "type": "deposit", "toPocketId": id(3),
            "amount": 100, "note": "" });
        ask(server, "/api/pocket-movements", body)
    };
    let all = shared.at_once(deposit);
    assert_eq!((count(&all, 200), count(&all, 409)), (5, 3), "{all:?}");
    assert_eq!(ana.money(&bank), (500, 500));

    // Nor does it leave to another account while the pocket holds it.
    let all = shared.at_once(|server, copy| {
        let body = json!({ "id": id(20 + copy as u8), "amount": 1, "fromAccountId": bank,
            "toAccountId": other, "date": "2025-12-29", "note": "" });
        ask(server, "/api/transfers", body)
    });
    assert_eq!(count(&all, 409), COPIES, "{all:?}");

    let debt = json!({ "id": id(30), "kind": "owe", "person": "Luz", "amount": 500, "accountId": null,
        "date": "2025-12-01", "dueDate": null, "note": "" });
    ana.ok("POST", "debts", debt);
    let path = format!("/api/debts/{}/payments", id(30));
    let all = shared.at_once(|server, copy| {
        let body = json!({ "id": id(40 + copy as u8), "amount": 100, "accountId": other, "date": "2025-12-29" });
        ask(server, &path, body)
    });
    assert_eq!((count(&all, 200), count(&all, 409)), (5, 3), "{all:?}");
    assert_eq!(ana.money(&other), (-500, 0));
}

#[test]
fn the_same_request_many_times_is_saved_once() {
    let shared = Shared::new("same");
    let server = shared.server();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    ana.ok("POST", "pockets", pocket(3, &bank, 10));
    let income = ana.movement(4, &bank, "Salario", 1000);
    let all = shared.at_once(|server, _| {
        server
            .as_user(&ana.cookie, "POST", "/api/transactions", income.clone())
            .status
    });
    assert_eq!(count(&all, 200), COPIES, "{all:?}");
    // Its part went to the pocket once too.
    assert_eq!(ana.money(&bank), (1000, 100));
}

#[test]
fn what_repeats_is_recorded_once_by_many_phones() {
    let shared = Shared::new("repeats");
    let server = shared.server();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 1000);
    let mut contributes = pocket(3, &bank, 0);
    (contributes["autoAmount"], contributes["autoDay"]) = (json!(10), json!(5));
    ana.ok("POST", "pockets", contributes);
    let mut rule = ana.movement(5, &bank, "Mercado", 1);
    (rule["frequency"], rule["date"]) = (json!("weekly"), json!("2025-12-30"));
    rule["active"] = json!(true);
    ana.ok("POST", "recurring", rule);
    // As if the last time had been long ago.
    server
        .db
        .0
        .borrow()
        .execute_batch(
            "UPDATE pockets SET auto_since = '2025-10-01';
             UPDATE recurring_transactions SET start_date = '2025-12-08', next_date = '2025-12-08'",
        )
        .unwrap();
    let all = shared.at_once(|server, _| {
        server
            .as_user(&ana.cookie, "POST", "/api/pocket-schedule", Json::Null)
            .status
    });
    assert_eq!(count(&all, 200), COPIES, "{all:?}");
    // The 8th, the 15th, the 22nd and the 29th, and October, November and December.
    assert_eq!(ana.money(&bank), (996, 30));
}

#[test]
fn two_rules_that_go_together_are_never_broken() {
    let shared = Shared::new("rules");
    let server = shared.server();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 0);
    // Four pockets of 25 % fit in an income.
    let all = shared.at_once(|server, copy| {
        let body = pocket(10 + copy as u8, &bank, 25);
        server
            .as_user(&ana.cookie, "POST", "/api/pockets", body)
            .status
    });
    assert_eq!((count(&all, 200), count(&all, 409)), (4, 4), "{all:?}");

    // An account is archived empty, or it gets the movement, but not both.
    for round in 0..5 {
        let account = ana.account(30 + round, "Vacía", 0);
        let mut movement = ana.movement(40 + round, &account, "Mercado", 5);
        movement["note"] = json!("");
        let all = shared.at_once(|server, copy| {
            let ask = |method: &str, path: &str, body: Json| {
                server.as_user(&ana.cookie, method, path, body).status
            };
            if copy % 2 == 0 {
                let path = format!("/api/accounts/{account}/status");
                ask("PUT", &path, json!({ "archived": true }))
            } else {
                ask("POST", "/api/transactions", movement.clone())
            }
        });
        let is_archived = ana.get(&format!("accounts/{account}"))["archived"] == true;
        let balance = ana.money(&account).0;
        assert_eq!(balance, if is_archived { 0 } else { -5 }, "{all:?}");
    }
}

#[test]
fn a_username_belongs_to_one_person() {
    let shared = Shared::new("username");
    let all = shared.at_once(|server, _| server.sign_up("ana").status);
    assert_eq!((count(&all, 200), count(&all, 400)), (1, 7), "{all:?}");
    let server = shared.server();
    for table in ["auth_users", "auth_credentials", "auth_sessions"] {
        assert_eq!(server.count(&format!("SELECT count(*) FROM {table}")), 1);
    }
}

#[test]
fn guessing_at_the_same_time_gives_no_more_attempts() {
    let shared = Shared::new("guess");
    let server = shared.server();
    server.sign_up("ana");
    let all = shared.at_once(|server, copy| {
        let tries = (0..3).map(|n| server.sign_in("ana", &format!("no-es-{copy}-{n}")).status);
        tries.filter(|status| *status == 401).count() as u16
    });
    assert_eq!(all.iter().sum::<u16>(), 10, "{all:?}");
}

/// The database of a slow request: while it checks the password, somebody else does something.
struct Slow {
    db: Memory,
    meanwhile: std::cell::RefCell<Option<Pin<Box<dyn Future<Output = ()>>>>>,
    trips: std::cell::Cell<usize>,
}

impl Database for Slow {
    type Stream = bool;

    async fn step(
        &self,
        begun: &mut bool,
        statements: Vec<Statement>,
        end: bool,
    ) -> Result<Vec<Vec<Row>>, Error> {
        self.trips.set(self.trips.get() + 1);
        if self.trips.get() == 2 {
            let work = self.meanwhile.borrow_mut().take();
            work.expect("it happens once").await;
        }
        self.db.step(begun, statements, end).await
    }

    async fn undo(&self, begun: bool) {
        self.db.undo(begun).await;
    }
}

/// Somebody knows the old password and has a session. The owner recovers the account with their
/// code in the middle of what the other one asks. Gives the status of that.
fn while_the_owner_recovers(path: &str, body: Json) -> (Server, u16) {
    let server = Server::new();
    let stolen = cookie(&server.sign_up("ana"));
    let password = json!({ "password": PASSWORD });
    let code = json_of(&server.as_user(&stolen, "POST", "recovery-code", password))["code"].clone();
    let owner = Server {
        db: server.db.clone(),
        ..Server::new()
    };
    let recover = async move {
        let body = json!({ "user": "ana", "code": code, "password": "clave-de-ana-7" });
        let headers = [
            ("content-type", "application/json"),
            ("expo-origin", "nuvora://"),
        ];
        let (db, body) = (owner.db.clone(), body.to_string());
        let answer = owner.answer(db, "POST", "sign-in/recovery", &headers, &body);
        assert_eq!(answer.await.status, 200);
    };
    let slow = Slow {
        db: server.db.clone(),
        meanwhile: std::cell::RefCell::new(Some(Box::pin(recover))),
        trips: 0.into(),
    };
    let headers = [
        ("content-type", "application/json"),
        ("expo-origin", "nuvora://"),
        ("cookie", stolen.as_str()),
    ];
    let status = server
        .send_to(slow, "POST", path, &headers, &body.to_string())
        .status;
    // Only the owner is inside, with their new password.
    assert_eq!(server.count("SELECT count(*) FROM auth_users"), 1, "{path}");
    assert_eq!(
        server.count("SELECT count(*) FROM auth_sessions"),
        1,
        "{path}"
    );
    assert_eq!(
        server.sign_in("ana", "clave-de-ana-7").status,
        200,
        "{path}"
    );
    (server, status)
}

#[test]
fn an_old_password_does_not_get_in_while_it_changes() {
    let body = json!({ "username": "ana", "password": PASSWORD });
    let (_, status) = while_the_owner_recovers("sign-in/username", body);
    assert_eq!(status, 401);
}

#[test]
fn who_is_thrown_out_does_not_finish_what_they_were_doing() {
    let new = |others: bool| json!({ "currentPassword": PASSWORD, "newPassword": "clave-de-otro-7", "revokeOtherSessions": others });
    for (path, body) in [
        ("change-password", new(false)),
        ("change-password", new(true)),
        ("recovery-code", json!({ "password": PASSWORD })),
        ("delete-user", json!({ "password": PASSWORD })),
    ] {
        let before = "SELECT count(*) FROM auth_recovery_codes WHERE created_at >= 0";
        let (server, status) = while_the_owner_recovers(path, body);
        assert_eq!(status, 401, "{path}");
        assert_eq!(server.count(before), 1);
    }
}
