//! That a copy of the database does not tell who somebody is, where they are, nor whom they owe.

use crate::common::*;
use serde_json::{Value as Json, json};

const SECRETS: [&str; 4] = ["Ana María", "Tía Gloria", "la cirugía", "Doña Rosa"];
/// Where `Server` says that it is asked from.
const PLACE: [&str; 2] = ["203.0.113.7", "okhttp"];

fn debt(number: u8, person: &str, note: &str) -> Json {
    json!({
        "id": id(number), "kind": "owe", "person": person, "amount": 5000, "accountId": null,
        "date": "2025-12-29", "dueDate": null, "note": note
    })
}

/// Every text of every table, as somebody who copies the database would see it.
fn whole_database(server: &Server) -> String {
    let db = server.db.0.borrow();
    let mut tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")
        .unwrap();
    let names = tables.query_map([], |row| row.get::<_, String>(0)).unwrap();
    let mut all = String::new();
    for name in names {
        let mut query = db
            .prepare(&format!("SELECT * FROM {}", name.unwrap()))
            .unwrap();
        let count = query.column_count();
        let mut rows = query.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            for place in 0..count {
                all += &format!("{:?}\n", row.get_ref(place).unwrap().as_str());
            }
        }
    }
    all
}

fn assert_hidden(server: &Server) {
    let all = whole_database(server);
    assert!(all.contains("enc1:"));
    for secret in SECRETS.iter().chain(&PLACE) {
        assert!(!all.contains(secret), "{secret}");
    }
}

#[test]
fn where_somebody_is_signed_in_is_hidden() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    server.sign_in("ana", "no-es-esta-9");
    server.sign_in("nadie", "no-es-esta-9");
    assert_hidden(&server);
    // Each attempt is still counted, without telling of whom.
    assert!(server.count("SELECT count(*) FROM auth_rate_limits") > 2);
    let (seen, _) = server.session(&ana.cookie);
    assert_eq!(seen["session"]["ipAddress"], PLACE[0]);
    assert_eq!(ana.get("devices")[0]["name"], "App en Android");

    // One from before is hidden when it is renewed.
    let as_before = "UPDATE auth_sessions SET ip_address = '203.0.113.7', user_agent = 'okhttp/5'";
    server.db.0.borrow().execute_batch(as_before).unwrap();
    assert_eq!(ana.get("devices")[0]["name"], "App en Android");
    server.now.set(START + 2 * DAY);
    let (seen, _) = server.session(&ana.cookie);
    assert_eq!(seen["session"]["ipAddress"], PLACE[0]);
    assert_hidden(&server);
}

#[test]
fn what_is_written_in_a_pocket_is_hidden() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let bank = ana.account(1, "Banco", 100_000);
    let pocket = json!({
        "id": id(2), "name": "Viaje", "description": SECRETS[2], "accountId": bank,
        "goalAmount": null, "deadline": null, "autoAmount": null, "autoDay": null, "incomePercent": 0
    });
    let deposit = json!({
        "id": id(3), "type": "deposit", "toPocketId": id(2), "amount": 1000, "note": SECRETS[1]
    });
    // Twice: it is still the same one.
    for _ in 0..2 {
        ana.ok("POST", "pockets", pocket.clone());
        ana.ok("POST", "pocket-movements", deposit.clone());
    }
    ana.ok("PUT", &format!("pockets/{}", id(2)), pocket);
    assert_hidden(&server);
    let see = || {
        assert_eq!(ana.get("pockets")[0]["description"], SECRETS[2]);
        assert_eq!(
            ana.get(&format!("pockets/{}", id(2)))["description"],
            SECRETS[2]
        );
        let moved = ana.get(&format!("pockets/{}/movements", id(2)));
        assert_eq!(moved[0]["note"], SECRETS[1]);
        let csv = ana.get("export")["csv"].as_str().unwrap().to_owned();
        assert!(csv.contains(";Viaje;;Tía Gloria\r\n"), "{csv}");
    };
    see();
    let as_before = format!(
        "UPDATE pockets SET description = '{}'; UPDATE pocket_movements SET note = '{}'",
        SECRETS[2], SECRETS[1]
    );
    server.db.0.borrow().execute_batch(&as_before).unwrap();
    see();
    assert_hidden(&server);
    see();
}

fn sign_up(server: &Server) -> String {
    let body = json!({ "name": SECRETS[0], "username": "ana", "password": PASSWORD });
    cookie(&server.post("sign-up/email", body))
}

#[test]
fn a_copy_of_the_database_does_not_tell_names_nor_debts() {
    let server = Server::new();
    let ana = User {
        server: &server,
        cookie: sign_up(&server),
    };
    ana.ok("POST", "debts", debt(1, SECRETS[1], SECRETS[2]));
    // Sending it again still is the same one, although it is never encrypted in the same way.
    ana.ok("POST", "debts", debt(1, SECRETS[1], SECRETS[2]));
    assert_eq!(ana.no("POST", "debts", debt(1, SECRETS[3], "")).0, 409);
    ana.ok("POST", "debts", debt(2, "Otra persona", ""));
    ana.ok("PUT", &format!("debts/{}", id(2)), debt(2, SECRETS[3], ""));
    let pay = json!({ "id": id(3), "amount": 100, "accountId": null, "date": "2025-12-29" });
    ana.ok("POST", &format!("debts/{}/payments", id(1)), pay);
    assert_hidden(&server);

    // Whoever it belongs to sees it as always.
    let (seen, _) = server.session(&ana.cookie);
    assert_eq!(seen["user"]["name"], SECRETS[0]);
    let debts = ana.get("debts").to_string();
    for secret in &SECRETS[1..] {
        assert!(debts.contains(secret), "{secret}");
    }
    assert!(!debts.contains("enc1:"));
    let csv = ana.get("export")["csv"].as_str().unwrap().to_owned();
    assert!(csv.contains(";Tía Gloria, la cirugía\r\n"), "{csv}");
    assert!(
        csv.contains("Abono pagado;100;;;;;;Tía Gloria\r\n"),
        "{csv}"
    );
    assert!(csv.contains(";Doña Rosa\r\n"), "{csv}");
    assert!(!csv.contains("enc1:"), "{csv}");
}

#[test]
fn a_changed_name_is_also_hidden() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let answer = server.as_user(&ana, "POST", "update-user", json!({ "name": SECRETS[0] }));
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_hidden(&server);
    assert_eq!(server.session(&ana).0["user"]["name"], SECRETS[0]);
    let answer = json_of(&server.sign_in("ana", PASSWORD));
    assert_eq!(answer["user"]["name"], SECRETS[0]);
}

#[test]
fn what_was_there_before_is_hidden_when_its_owner_comes_back() {
    let server = Server::new();
    let ana = User {
        server: &server,
        cookie: sign_up(&server),
    };
    ana.ok("POST", "debts", debt(1, "x", "x"));
    let as_before = format!(
        "UPDATE auth_users SET name = '{}'; UPDATE debts SET person = '{}', note = '{}'",
        SECRETS[0], SECRETS[1], SECRETS[2]
    );
    server.db.0.borrow().execute_batch(&as_before).unwrap();
    for _ in 0..2 {
        assert_eq!(server.session(&ana.cookie).0["user"]["name"], SECRETS[0]);
        let debts = ana.get("debts");
        assert_eq!(debts[0]["person"], SECRETS[1]);
        assert_eq!(debts[0]["note"], SECRETS[2]);
        assert_hidden(&server);
    }
}

#[test]
fn with_a_damaged_one_nothing_of_it_is_told() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    ana.ok("POST", "debts", debt(1, SECRETS[1], ""));
    // The name of a user is not taken for the person of a debt.
    let moved = "UPDATE debts SET person = (SELECT name FROM auth_users)";
    server.db.0.borrow().execute_batch(moved).unwrap();
    let (status, answer) = ana.ask("GET", "debts", Json::Null);
    assert_eq!(status, 500);
    assert_eq!(
        answer,
        json!({ "error": "No se pudo acceder a tus datos." })
    );
}
