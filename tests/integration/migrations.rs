//! The changes of the tables, over a database that already has people.

use rusqlite::Connection;

use crate::common::MIGRATIONS;

fn with_people(usernames: &[&str]) -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(MIGRATIONS[0]).unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    for (id, username) in usernames.iter().enumerate() {
        db.execute_batch(&format!(
            "INSERT INTO auth_users (id, name, email, created_at, updated_at, username)
               VALUES ('{id}', 'x', '{id}@casa.co', 0, 0, {username});
             INSERT INTO auth_sessions (id, token, user_id, expires_at, created_at, updated_at)
               VALUES ('{id}', '{id}', '{id}', 1, 0, 0);
             INSERT INTO accounts (id, name, type, initial_balance, user_id)
               VALUES ('{id}', 'Banco', 'bank', 5000, '{id}');"
        ))
        .unwrap();
    }
    db
}

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

const EMAILS: &str =
    "SELECT count(*) FROM pragma_table_info('auth_users') WHERE name LIKE 'email%'";

#[test]
fn removing_the_email_keeps_everything_else() {
    let db = with_people(&["'ana'", "'luis'"]);
    db.execute_batch(MIGRATIONS[1]).unwrap();
    assert_eq!(count(&db, EMAILS), 0);
    for table in ["auth_users", "auth_sessions", "accounts"] {
        assert_eq!(count(&db, &format!("SELECT count(*) FROM {table}")), 2);
    }
    assert_eq!(
        count(&db, "SELECT sum(initial_balance) FROM accounts"),
        10_000
    );
}

#[test]
fn nothing_of_the_old_codes_stays() {
    let db = with_people(&["'ana'"]);
    db.execute_batch(
        "INSERT INTO auth_verifications (id, identifier, value, expires_at, created_at, updated_at)
           VALUES ('1', 'ana@casa.co', 'x', 0, 0, 0)",
    )
    .unwrap();
    for migration in &MIGRATIONS[1..] {
        db.execute_batch(migration).unwrap();
    }
    assert_eq!(count(&db, "SELECT count(*) FROM auth_verifications"), 0);
    assert_eq!(count(&db, "SELECT count(*) FROM auth_users"), 1);
    // Forgetting the sessions that ended does not read all of them.
    let plan: String = db
        .query_row(
            "EXPLAIN QUERY PLAN DELETE FROM auth_sessions WHERE expires_at <= 1",
            [],
            |row| row.get(3),
        )
        .unwrap();
    assert!(plan.contains("auth_sessions_expires"), "{plan}");
}

#[test]
fn the_email_stays_while_somebody_has_no_username() {
    let db = with_people(&["'ana'", "NULL"]);
    assert!(db.execute_batch(MIGRATIONS[1]).is_err());
    db.execute_batch("ROLLBACK").unwrap();
    assert_eq!(count(&db, EMAILS), 2);
}
