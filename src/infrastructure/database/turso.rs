//! How Turso is asked over HTTP: https://docs.turso.tech/sdk/http/reference

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use serde_json::{Value as Json, json};

use crate::infrastructure::database::{Error, Row, Statement, Value};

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

/// Whether it is a whole transaction that writes nothing. Asking it again is safe.
pub fn only_reads(stream: &Stream, statements: &[Statement], end: bool) -> bool {
    end && stream.baton.is_none() && statements.iter().all(Statement::only_reads)
}

/// Each step only runs if the one before went well.
pub fn question(stream: &Stream, statements: &[Statement], end: bool) -> Json {
    // Only one can write at a time. Reading does not have to wait for it, nor make it wait.
    let begin = if only_reads(stream, statements, end) {
        "BEGIN"
    } else {
        "BEGIN IMMEDIATE"
    };
    let begin = stream.baton.is_none().then(|| json!({ "sql": begin }));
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
        serde_json::from_str(text).map_err(|_| Error::Unexpected("it is not JSON".into()))?;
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
        .ok_or_else(|| Error::Unexpected("there are no results".into()))?;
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
        .ok_or_else(|| Error::Unexpected("some rows are missing".into()))
}

fn reason(error: &Json) -> Error {
    Error::Refused(error["message"].as_str().unwrap_or("no reason").into())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(sql: &'static str) -> Statement {
        Statement {
            sql: sql.into(),
            values: vec![],
        }
    }

    fn begin(statements: &[Statement], end: bool) -> Json {
        question(&Stream::default(), statements, end)["requests"][0]["batch"]["steps"][0]["stmt"]["sql"]
            .clone()
    }

    #[test]
    fn only_what_writes_locks_the_database() {
        let (read, write) = (plain("SELECT 1"), plain("DELETE FROM debts"));
        assert_eq!(begin(&[read.clone(), read.clone()], true), "BEGIN");
        assert_eq!(begin(&[read.clone(), write], true), "BEGIN IMMEDIATE");
        // It looks before it writes: nobody else can write in the meantime.
        assert_eq!(begin(std::slice::from_ref(&read), false), "BEGIN IMMEDIATE");
        let open = Stream {
            baton: Some("next".into()),
            endpoint: None,
        };
        assert!(!only_reads(&open, &[read], true));
    }

    fn open() -> Stream {
        Stream {
            baton: Some("first".into()),
            endpoint: None,
        }
    }

    /// What Turso says when the batch ran, with what each step gave.
    fn reply(results: Json, errors: Json) -> String {
        let result = json!({ "step_results": results, "step_errors": errors });
        json!({
            "baton": "next",
            "base_url": null,
            "results": [{ "type": "ok", "response": { "type": "batch", "result": result } }],
        })
        .to_string()
    }

    #[test]
    fn the_address_of_turso_becomes_one_of_the_web() {
        for (url, expected) in [
            ("libsql://a.turso.io", "https://a.turso.io/v2/pipeline"),
            ("https://a.turso.io/", "https://a.turso.io/v2/pipeline"),
            ("http://127.0.0.1:8126", "http://127.0.0.1:8126/v2/pipeline"),
        ] {
            assert_eq!(endpoint(url), expected);
        }
    }

    #[test]
    fn each_step_waits_for_the_one_before_and_a_failure_undoes_all() {
        let write = Statement {
            sql: "DELETE FROM debts WHERE id = ?".into(),
            values: vec![
                Value::Null,
                // JavaScript would round it.
                Value::Integer(9_007_199_254_740_993),
                Value::Real(33.33),
                Value::Text("ñ".into()),
            ],
        };
        let args = json!([
            { "type": "null" },
            { "type": "integer", "value": "9007199254740993" },
            { "type": "float", "value": 33.33 },
            { "type": "text", "value": "ñ" },
        ]);
        let after = |step: usize| json!({ "type": "ok", "step": step });
        let undo = |step: usize| {
            json!({
                "stmt": { "sql": "ROLLBACK" },
                "condition": { "type": "not", "cond": { "type": "ok", "step": step } },
            })
        };
        let delete = json!({ "sql": write.sql, "args": args, "want_rows": true });
        assert_eq!(
            question(&Stream::default(), std::slice::from_ref(&write), true),
            json!({
                "baton": null,
                "requests": [
                    { "type": "batch", "batch": { "steps": [
                        { "stmt": { "sql": "BEGIN IMMEDIATE" } },
                        { "stmt": delete, "condition": after(0) },
                        { "stmt": { "sql": "COMMIT" }, "condition": after(1) },
                        undo(2),
                    ] } },
                    { "type": "close" },
                ],
            })
        );
        // In the middle of a transaction it neither begins again nor ends it.
        assert_eq!(
            question(&open(), &[write], false),
            json!({
                "baton": "first",
                "requests": [{ "type": "batch", "batch": { "steps": [{ "stmt": delete }, undo(0)] } }],
            })
        );
        assert_eq!(
            goodbye(&open()),
            json!({ "baton": "first", "requests": [{ "type": "close" }] })
        );
    }

    #[test]
    fn gives_the_rows_of_what_was_asked_and_nothing_else() {
        let nothing = json!({ "rows": [] });
        let one = json!({ "rows": [[
            { "type": "null" },
            { "type": "integer", "value": "9007199254740993" },
            { "type": "float", "value": 33.33 },
            { "type": "text", "value": "ñ" },
            { "type": "blob", "base64": "aG9sYQ" },
        ]] });
        let expected = [
            Value::Null,
            Value::Integer(9_007_199_254_740_993),
            Value::Real(33.33),
            Value::Text("ñ".into()),
            Value::Text("hola".into()),
        ];
        // The first trip also begins, and what that step gives is not of anybody.
        let mut stream = Stream::default();
        let text = reply(json!([nothing, one, nothing, null]), json!([null, null]));
        let rows = answer(&mut stream, &text, 2).unwrap();
        assert_eq!((rows.len(), rows[0].len(), rows[1].len()), (2, 1, 0));
        assert_eq!(rows[0][0].0, expected);
        assert_eq!(stream.baton.as_deref(), Some("next"));

        let text = reply(json!([one, null]), json!([]));
        let rows = answer(&mut stream, &text, 1).unwrap();
        assert_eq!(rows[0][0].0, expected);
    }

    #[test]
    fn goes_on_where_turso_says_until_it_ends() {
        let mut stream = open();
        let mut text: Json = serde_json::from_str(&reply(json!([]), json!([]))).unwrap();
        text["base_url"] = json!("https://b.turso.io");
        answer(&mut stream, &text.to_string(), 0).unwrap();
        let moved = Some("https://b.turso.io/v2/pipeline");
        assert_eq!(stream.endpoint.as_deref(), moved);
        // Without another one, it stays there.
        text["base_url"] = Json::Null;
        text["baton"] = Json::Null;
        answer(&mut stream, &text.to_string(), 0).unwrap();
        assert_eq!(stream.endpoint.as_deref(), moved);
        assert_eq!(stream.baton, None);
    }

    #[test]
    fn a_failure_is_never_taken_for_an_answer() {
        let fail = |text: &str| {
            answer(&mut Stream::default(), text, 1)
                .unwrap_err()
                .to_string()
        };
        let nothing = json!({ "rows": [] });
        let taken = json!({ "message": "UNIQUE constraint failed: users.username" });
        assert_eq!(
            fail(&reply(json!([nothing, null, null]), json!([null, taken]))),
            "the database refused it: UNIQUE constraint failed: users.username"
        );
        let expired =
            json!({ "results": [{ "type": "error", "error": { "message": "expired" } }] });
        assert_eq!(
            fail(&expired.to_string()),
            "the database refused it: expired"
        );
        assert_eq!(fail("{}"), "the database refused it: no reason");
        for (text, reason) in [
            ("<html>".to_owned(), "it is not JSON"),
            (reply(Json::Null, Json::Null), "there are no results"),
            (reply(json!([nothing]), json!([])), "some rows are missing"),
            (
                reply(json!([nothing, null]), json!([])),
                "some rows are missing",
            ),
            (
                reply(
                    json!([nothing, { "rows": [[{ "type": "other" }]] }]),
                    json!([]),
                ),
                "some rows are missing",
            ),
        ] {
            assert_eq!(
                fail(&text),
                format!("the database answered something else: {reason}")
            );
        }
    }
}
