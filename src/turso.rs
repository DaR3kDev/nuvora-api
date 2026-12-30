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

/// An open transaction, which Turso finds again with the last text it gave.
#[derive(Default)]
pub struct Stream {
    pub baton: Option<String>,
    /// Turso can ask to go on somewhere else.
    pub endpoint: Option<String>,
}

/// Each step only runs if the one before went well.
pub fn question(stream: &Stream, statements: &[Statement], end: bool) -> Json {
    let begin = stream
        .baton
        .is_none()
        .then(|| json!({ "sql": "BEGIN IMMEDIATE" }));
    let commit = end.then(|| json!({ "sql": "COMMIT" }));
    let middle = statements.iter().map(|statement| {
        let args: Vec<Json> = statement.values.iter().map(encode).collect();
        json!({ "sql": statement.sql, "args": args, "want_rows": true })
    });
    let mut steps: Vec<Json> = begin
        .into_iter()
        .chain(middle)
        .chain(commit)
        .enumerate()
        .map(|(place, stmt)| {
            if place == 0 {
                json!({ "stmt": stmt })
            } else {
                json!({ "stmt": stmt, "condition": { "type": "ok", "step": place - 1 } })
            }
        })
        .collect();
    if let Some(last) = steps.len().checked_sub(1) {
        steps.push(json!({
            "stmt": { "sql": "ROLLBACK" },
            "condition": { "type": "not", "cond": { "type": "ok", "step": last } },
        }));
    }
    let mut requests = vec![json!({ "type": "batch", "batch": { "steps": steps } })];
    if end {
        requests.push(json!({ "type": "close" }));
    }
    json!({ "baton": stream.baton, "requests": requests })
}

/// Closing a transaction that did not end undoes it.
pub fn goodbye(stream: &Stream) -> Json {
    json!({ "baton": stream.baton, "requests": [{ "type": "close" }] })
}

fn encode(value: &Value) -> Json {
    match value {
        Value::Null => json!({ "type": "null" }),
        // As a text, because JavaScript cannot hold all of them.
        Value::Integer(number) => json!({ "type": "integer", "value": number.to_string() }),
        Value::Real(number) => json!({ "type": "float", "value": number }),
        Value::Text(text) => json!({ "type": "text", "value": text }),
    }
}

pub fn answer(stream: &mut Stream, text: &str, count: usize) -> Result<Vec<Vec<Row>>, Error> {
    let answer: Json =
        serde_json::from_str(text).map_err(|_| Error("Turso did not answer JSON".into()))?;
    let had_begun = stream.baton.is_some();
    stream.baton = answer["baton"].as_str().map(Into::into);
    if let Some(url) = answer["base_url"].as_str() {
        stream.endpoint = Some(endpoint(url));
    }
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
        .skip(usize::from(!had_begun))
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
        "float" => Value::Real(value["value"].as_f64()?),
        "text" => Value::Text(value["value"].as_str()?.into()),
        "blob" => Value::Text(
            String::from_utf8(STANDARD_NO_PAD.decode(value["base64"].as_str()?).ok()?).ok()?,
        ),
        _ => return None,
    })
}
