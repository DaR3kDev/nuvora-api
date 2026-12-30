//! How Turso is asked over HTTP: https://docs.turso.tech/sdk/http/reference

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use serde_json::{Value as Json, json};

use crate::db::{Error, Row, Statement, Value};

/// Where to ask, from the address that Turso gives.
pub fn endpoint(url: &str) -> String {
    let url = url.trim_end_matches('/');
    let url = url
        .strip_prefix("libsql://")
        .map_or_else(|| url.into(), |host| format!("https://{host}"));
    format!("{url}/v2/pipeline")
}

/// One transaction: each step only runs if the one before went well.
pub fn question(statements: &[Statement]) -> Json {
    let last = statements.len();
    let mut steps = vec![json!({ "stmt": { "sql": "BEGIN IMMEDIATE" } })];
    for (index, statement) in statements.iter().enumerate() {
        let args: Vec<Json> = statement.values.iter().map(encode).collect();
        steps.push(json!({
            "stmt": { "sql": statement.sql, "args": args, "want_rows": true },
            "condition": { "type": "ok", "step": index },
        }));
    }
    steps.push(json!({ "stmt": { "sql": "COMMIT" }, "condition": { "type": "ok", "step": last } }));
    steps.push(json!({
        "stmt": { "sql": "ROLLBACK" },
        "condition": { "type": "not", "cond": { "type": "ok", "step": last + 1 } },
    }));
    json!({ "requests": [{ "type": "batch", "batch": { "steps": steps } }, { "type": "close" }] })
}

fn encode(value: &Value) -> Json {
    match value {
        Value::Null => json!({ "type": "null" }),
        // As a text, because JavaScript cannot hold all of them.
        Value::Integer(number) => json!({ "type": "integer", "value": number.to_string() }),
        Value::Text(text) => json!({ "type": "text", "value": text }),
    }
}

pub fn answer(text: &str, count: usize) -> Result<Vec<Vec<Row>>, Error> {
    let answer: Json =
        serde_json::from_str(text).map_err(|_| Error("Turso did not answer JSON".into()))?;
    let first = &answer["results"][0];
    if first["type"] != "ok" {
        return Err(reason(&first["error"]));
    }
    let result = &first["response"]["result"];
    let steps = result["step_results"]
        .as_array()
        .ok_or_else(|| Error("Turso answered something else".into()))?;
    // The rollback does not run when all went well, and only its own error could be at the end.
    if let Some(error) = result["step_errors"]
        .as_array()
        .and_then(|all| all.iter().find(|one| !one.is_null()))
    {
        return Err(reason(error));
    }
    let rows: Option<Vec<Vec<Row>>> = steps
        .iter()
        .skip(1)
        .take(count)
        .map(|step| {
            step["rows"]
                .as_array()?
                .iter()
                .map(|row| {
                    row.as_array()?
                        .iter()
                        .map(decode)
                        .collect::<Option<_>>()
                        .map(Row)
                })
                .collect()
        })
        .collect();
    rows.filter(|rows| rows.len() == count)
        .ok_or_else(|| Error("Turso left out some rows".into()))
}

fn reason(error: &Json) -> Error {
    Error(error["message"].as_str().unwrap_or("Turso failed").into())
}

fn decode(value: &Json) -> Option<Value> {
    Some(match value["type"].as_str()? {
        "null" => Value::Null,
        "integer" => Value::Integer(value["value"].as_str()?.parse().ok()?),
        // Sums of money can come like this, and are always whole.
        "float" => Value::Integer(value["value"].as_f64()? as i64),
        "text" => Value::Text(value["value"].as_str()?.into()),
        "blob" => Value::Text(
            String::from_utf8(STANDARD_NO_PAD.decode(value["base64"].as_str()?).ok()?).ok()?,
        ),
        _ => return None,
    })
}
