//! What is just inside of a limit, and what each form says of what is just outside.

use serde_json::json;

use crate::common::{Server, cookie};

const ID: &str = "00000001-0000-4000-8000-000000000001";

#[test]
fn each_limit_keeps_the_words_of_the_app() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let told = |field: &str, value: serde_json::Value| {
        let mut body = json!({
            "id": ID, "name": "Una", "type": "card", "initialBalance": 0, "creditLimit": 1,
            "cutoffDay": 1, "paymentDay": 31,
        });
        body[field] = value;
        let answer = server.as_user(&ana, "POST", "/api/accounts", body);
        // So that the next one starts the same.
        let clean = "DELETE FROM accounts";
        server.db.0.borrow().execute_batch(clean).unwrap();
        answer.body
    };
    let long = "El nombre admite máximo 40 caracteres.";
    let large = "El saldo inicial es demasiado grande.";
    let day = "Escribe un día de corte entre 1 y 31.";
    for (field, inside, outside, expected) in [
        ("name", json!("ñ".repeat(40)), json!("ñ".repeat(41)), long),
        // An emoji counts as two, as in the forms.
        ("name", json!("😀".repeat(20)), json!("😀".repeat(21)), long),
        (
            "name",
            json!(" a "),
            json!("  "),
            "Escribe un nombre para la cuenta.",
        ),
        (
            "initialBalance",
            json!(999_999_999_999_i64),
            json!(1_000_000_000_000_i64),
            large,
        ),
        (
            "initialBalance",
            json!(-999_999_999_999_i64),
            json!(-1_000_000_000_000_i64),
            large,
        ),
        (
            "creditLimit",
            json!(1),
            json!(0),
            "Escribe un cupo mayor que cero.",
        ),
        ("cutoffDay", json!(31), json!(32), day),
        ("cutoffDay", json!(1.0), json!(0), day),
    ] {
        assert_eq!(
            told(field, inside),
            json!({ "id": ID }).to_string(),
            "{field}"
        );
        assert_eq!(
            told(field, outside),
            json!({ "error": expected }).to_string()
        );
    }
}

#[test]
fn of_two_mistakes_the_same_one_is_always_told() {
    let server = Server::new();
    let ana = cookie(&server.sign_up("ana"));
    let wrong = json!({ "name": " ", "image": "symbol:nada", "monthStart": 32 });
    // Validator gives them in any order, which changes from one time to the next.
    for _ in 0..20 {
        let answer = server.as_user(&ana, "POST", "/api/auth/update-user", wrong.clone());
        assert_eq!(answer.status, 400);
        assert!(
            answer.body.contains("Elige un día del 1 al 31."),
            "{}",
            answer.body
        );
    }
}
