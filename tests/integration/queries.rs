//! That no query reads what other people recorded, however much there is.

use std::cell::RefCell;
use std::rc::Rc;

use crate::common::*;
use nuvora_api::database::{Database, Error, Row, Statement};
use serde_json::{Value as Json, json};

/// Notes how SQLite solves each statement before running it.
#[derive(Clone)]
struct Watched {
    db: Memory,
    plans: Rc<RefCell<Vec<(String, String)>>>,
}

impl Database for Watched {
    type Stream = <Memory as Database>::Stream;

    async fn step(
        &self,
        stream: &mut Self::Stream,
        statements: Vec<Statement>,
        end: bool,
    ) -> Result<Vec<Vec<Row>>, Error> {
        for one in &statements {
            let explain = Statement {
                sql: format!("EXPLAIN QUERY PLAN {}", one.sql).into(),
                values: one.values.clone(),
            };
            for row in execute(&self.db.0.borrow(), explain)? {
                let step = row.text(3)?.to_owned();
                self.plans.borrow_mut().push((one.sql.to_string(), step));
            }
        }
        self.db.step(stream, statements, end).await
    }

    async fn undo(&self, stream: Self::Stream) {
        self.db.undo(stream).await;
    }
}

/// Another person with much more than anybody would record.
const CROWD: &str = "
    WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
    INSERT INTO transactions (id, user_id, type, amount, account_id, category_id, note, date)
    SELECT 'crowd' || i, a.user_id, 'expense', 1, a.id, (SELECT id FROM categories WHERE user_id = a.user_id AND type = 'expense'),
      'Nota ' || i, date('2025-12-29', '-' || (i % 1500) || ' days')
    FROM n, accounts a WHERE a.name = 'Mucho';
    WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
    INSERT INTO transfers (id, user_id, amount, from_account_id, to_account_id, date)
    SELECT 'crowd' || i, a.user_id, 1, a.id, b.id, date('2025-12-29', '-' || (i % 1500) || ' days')
    FROM n, accounts a, accounts b WHERE a.name = 'Mucho' AND b.name = 'Otro';
    WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
    INSERT INTO pocket_movements (id, user_id, type, origin, amount, to_pocket_id, date)
    SELECT 'crowd' || i, p.user_id, 'deposit', 'manual', 1, p.id, date('2025-12-29', '-' || (i % 1500) || ' days')
    FROM n, pockets p WHERE p.name = 'Mucho';
    ";

#[test]
fn no_query_reads_a_whole_table() {
    let server = Server::new();
    let ana = User::new(&server, "ana");
    let (many, other) = (
        ana.account(1, "Mucho", 1_000_000),
        ana.account(2, "Otro", 0),
    );
    let pocket = json!({
        "id": id(3), "name": "Mucho", "description": "", "accountId": many, "goalAmount": null,
        "deadline": null, "autoAmount": 10, "autoDay": 5, "incomePercent": 10
    });
    ana.ok("POST", "pockets", pocket);
    server.db.0.borrow().execute_batch(CROWD).unwrap();

    let watched = Watched {
        db: server.db.clone(),
        plans: Rc::default(),
    };
    let ask = |method: &str, path: &str, body: Json| {
        watched.plans.borrow_mut().clear();
        let headers = [
            ("content-type", "application/json"),
            ("expo-origin", "nuvora://"),
            ("cookie", ana.cookie.as_str()),
        ];
        let address = format!("/api/{path}");
        let answer = server.send_to(
            watched.clone(),
            method,
            &address,
            &headers,
            &body.to_string(),
        );
        assert_eq!(answer.status, 200, "{method} {path} {}", answer.body);
        for (sql, step) in watched.plans.borrow().iter() {
            // Its own temporary results, and the lists that come in the request.
            let is_small = ["json_each", "everything", "CONSTANT ROW", "("]
                .iter()
                .any(|name| step.contains(&format!("SCAN {name}")));
            let reads_all = step.contains("SCAN ") && !is_small;
            assert!(!reads_all, "{method} {path}: {step}\n{sql}");
        }
        assert!(!watched.plans.borrow().is_empty(), "{method} {path}");
    };
    for path in [
        "auth/get-session",
        "devices",
        "accounts",
        &format!("accounts/{many}"),
        "categories",
        "transactions?month=2025-12",
        "transactions/search?text=nota+7",
        "transfers?month=2025-12",
        "pockets",
        &format!("pockets/{}/movements", id(3)),
        "debts",
        "recurring",
        "budgets?month=2025-12",
        "salary-plan?month=2025-12",
        "streak?day=2025-12-29",
        "summary?month=2025-12",
        "history?month=2025-12",
        "export",
    ] {
        ask("GET", path, Json::Null);
    }
    let transfer = |amount: i64| {
        json!({
            "id": id(20), "amount": amount, "fromAccountId": other, "toAccountId": many,
            "date": "2025-12-29", "note": ""
        })
    };
    ask(
        "POST",
        "transactions",
        ana.movement(10, &many, "Salario", 1000),
    );
    ask(
        "PUT",
        &format!("transactions/{}", id(10)),
        ana.movement(10, &many, "Salario", 2000),
    );
    ask("DELETE", &format!("transactions/{}", id(10)), Json::Null);
    ask("POST", "transfers", transfer(5));
    ask("PUT", &format!("transfers/{}", id(20)), transfer(6));
    ask("DELETE", &format!("transfers/{}", id(20)), Json::Null);
    ask("POST", "pocket-schedule", Json::Null);
}
