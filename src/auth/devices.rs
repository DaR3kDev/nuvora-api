//! Where someone is signed in.

use serde_json::{Value, json};

use super::cookie;
use crate::Context;
use crate::db::Database;
use crate::http::{Failure, Request, Response};
use crate::sql;

/// In order: most browsers also say that they are Chrome or Safari.
const BROWSERS: [(&[&str], &str); 6] = [
    (&["Edg/", "Edge/", "EdgA/", "EdgiOS/"], "Edge"),
    (&["OPR/", "Opera"], "Opera"),
    (&["SamsungBrowser/"], "Samsung Internet"),
    (&["Firefox/", "FxiOS/"], "Firefox"),
    (&["Chrome/", "CriOS/"], "Chrome"),
    (&["Safari/"], "Safari"),
];
const SYSTEMS: [(&[&str], &str); 7] = [
    (&["iPhone"], "iPhone"),
    (&["iPad"], "iPad"),
    (&["Android"], "Android"),
    (&["Windows"], "Windows"),
    (&["Macintosh", "Mac OS X"], "Mac"),
    (&["CrOS"], "Chromebook"),
    (&["Linux"], "Linux"),
];

fn find(names: &[(&[&str], &'static str)], text: &str) -> Option<&'static str> {
    names
        .iter()
        .find(|(marks, _)| marks.iter().any(|mark| text.contains(mark)))
        .map(|(_, name)| *name)
}

/// What a request says of the device it comes from, which never includes its model, and whether it
/// is a phone with the app.
fn describe(text: &str) -> (String, bool) {
    // What the app says: the libraries of each system that make its requests.
    if text.starts_with("okhttp/") {
        return ("App en Android".into(), true);
    }
    if text.contains("CFNetwork/") {
        return ("App en iPhone".into(), true);
    }
    let name = match (find(&BROWSERS, text), find(&SYSTEMS, text)) {
        (Some(browser), Some(system)) => format!("{browser} en {system}"),
        (Some(name), None) | (None, Some(name)) => name.into(),
        (None, None) => "Dispositivo desconocido".into(),
    };
    (name, false)
}

/// Never gives the keys of the sessions: with one of them, anybody could get in.
pub async fn list<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let token = cookie::read(request, context.secret)?.ok_or(Failure::SIGNED_OUT)?;
    let answers = context
        .db
        .run(vec![sql!(
            "SELECT id, user_agent, token = ?1, created_at, updated_at FROM auth_sessions
             WHERE expires_at > ?2
               AND user_id = (SELECT user_id FROM auth_sessions WHERE token = ?1 AND expires_at > ?2)
             ORDER BY token = ?1 DESC, updated_at DESC",
            &token,
            context.now
        )])
        .await?;
    // The one that asks is always there.
    if answers[0].is_empty() {
        return Err(Failure::SIGNED_OUT);
    }
    let devices = answers[0]
        .iter()
        .map(|row| {
            let (name, is_app) = describe(row.maybe_text(1)?.unwrap_or_default());
            Ok(json!({
                "id": row.text(0)?, "name": name, "isApp": is_app, "current": row.integer(2)? == 1,
                "since": row.integer(3)?, "lastUsed": row.integer(4)?,
            }))
        })
        .collect::<Result<Value, Failure>>()?;
    Ok(Response::ok(&devices))
}

pub async fn close<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
    id: &str,
) -> Result<Response, Failure> {
    let token = cookie::read(request, context.secret)?.ok_or(Failure::SIGNED_OUT)?;
    let answers = context
        .db
        .run(vec![
            sql!(
                "SELECT id = ?3 FROM auth_sessions WHERE token = ?1 AND expires_at > ?2",
                &token,
                context.now,
                id
            ),
            sql!(
                "DELETE FROM auth_sessions WHERE id = ?3 AND token <> ?1
                   AND user_id = (SELECT user_id FROM auth_sessions WHERE token = ?1 AND expires_at > ?2)
                 RETURNING id",
                &token,
                context.now,
                id
            ),
        ])
        .await?;
    let asking = answers[0].first().ok_or(Failure::SIGNED_OUT)?;
    if asking.integer(0)? == 1 {
        // It would leave this device without knowing it: signing out also cleans what it keeps.
        return Err(Failure::said(
            400,
            "Para salir de aquí usa «Cerrar sesión».",
        ));
    }
    if answers[1].is_empty() {
        return Err(Failure::said(404, "Esa sesión ya estaba cerrada."));
    }
    Ok(Response::ok(&json!({ "ok": true })))
}

/// All of them, except the one that asks.
pub async fn close_others<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let token = cookie::read(request, context.secret)?.ok_or(Failure::SIGNED_OUT)?;
    let answers = context
        .db
        .run(vec![
            sql!(
                "SELECT 1 FROM auth_sessions WHERE token = ?1 AND expires_at > ?2",
                &token,
                context.now
            ),
            sql!(
                "DELETE FROM auth_sessions WHERE token <> ?1
                   AND user_id = (SELECT user_id FROM auth_sessions WHERE token = ?1 AND expires_at > ?2)",
                &token,
                context.now
            ),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(Failure::SIGNED_OUT);
    }
    Ok(Response::ok(&json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn names_devices_like_the_server_of_version_2() {
        let cases: Vec<(String, String, bool)> =
            serde_json::from_str(include_str!("../../tests/devices.json")).unwrap();
        for (text, name, is_app) in cases {
            assert_eq!(describe(&text), (name, is_app), "{text}");
        }
    }
}
