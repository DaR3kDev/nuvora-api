//! What someone changes of their own user. The delicate parts ask for the password again.

use serde::{Deserialize, Deserializer};
use serde_json::{Value as Json, json};

use super::attempts::{self, PASSWORD};
use super::session::{self, Session};
use super::user::{
    TAKEN, User, check_length, check_new_password, check_username, fold, is_avatar, is_name,
};
use super::{cookie, password};
use crate::Context;
use crate::db::{Database, Statement};
use crate::http::{Failure, Request, Response};
use crate::sql;

const SIGNED_OUT: Failure = Failure::code(401, "UNAUTHORIZED", "Unauthorized");

/// Who is asking, once their password was right. Its attempts are counted like the ones to sign in:
/// whoever finds a phone open could guess here.
pub async fn confirm<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
    password: &str,
) -> Result<(Session, User), Failure> {
    let now = context.now;
    let token = cookie::read(request, context.secret)?.ok_or(SIGNED_OUT)?;
    let answers = context
        .db
        .run(vec![
            attempts::forget_old(now),
            attempts::count(&attempts::address_key(request), &PASSWORD, now),
            session::query(&token, now),
            sql!(
                "SELECT c.password FROM auth_credentials c JOIN auth_sessions s ON s.user_id = c.user_id
                 WHERE s.token = ?1 AND c.provider_id = 'credential' AND c.password IS NOT NULL",
                &token
            ),
        ])
        .await?;
    attempts::check(&answers[1], &PASSWORD, now)?;
    let owner = session::read(&answers[2], token)?.ok_or(SIGNED_OUT)?;
    check_length(password)?;
    let hash = answers[3].first().ok_or(Failure::code(
        400,
        "CREDENTIAL_ACCOUNT_NOT_FOUND",
        "Credential account not found",
    ))?;
    if password::is_right(context.deriver, hash.text(0)?, password).await? {
        Ok(owner)
    } else {
        Err(Failure::code(400, "INVALID_PASSWORD", "Invalid password"))
    }
}

/// Tells an empty image, which goes back to the initial, from one that was not sent.
fn sent<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Changes {
    name: Option<String>,
    username: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    image: Option<Option<String>>,
    month_start: Option<i64>,
    email: Option<Json>,
}

pub async fn update_user<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let token = cookie::read(request, context.secret)?.ok_or(SIGNED_OUT)?;
    let Changes {
        name,
        username,
        image,
        month_start,
        email,
    } = request.json()?;
    if let Some(username) = &username {
        check_username(username).map_err(|(code, message)| Failure::code(400, code, message))?;
    }
    if email.is_some() {
        return Err(Failure::code(
            400,
            "EMAIL_CAN_NOT_BE_UPDATED",
            "Email can not be updated",
        ));
    }
    if month_start.is_some_and(|day| !(1..=31).contains(&day)) {
        return Err(Failure::code(
            400,
            "VALIDATION_ERROR",
            "Elige un día del 1 al 31.",
        ));
    }
    if name.as_ref().is_some_and(|name| !is_name(name))
        || image.iter().flatten().any(|image| !is_avatar(image))
    {
        return Err(Failure::code(400, "INVALID_USER", "Invalid name or image"));
    }
    if name.is_none() && username.is_none() && image.is_none() && month_start.is_none() {
        return Err(Failure::code(400, "NO_CHANGES", "No fields to update"));
    }
    let changed = context
        .db
        .run(vec![sql!(
            "UPDATE auth_users SET
               name = coalesce(?3, name),
               username = coalesce(?4, username),
               image = CASE WHEN ?5 = 1 THEN ?6 ELSE image END,
               month_start = coalesce(?7, month_start),
               updated_at = ?2
             WHERE id = (SELECT user_id FROM auth_sessions WHERE token = ?1 AND expires_at > ?2)
             RETURNING id",
            &token,
            context.now,
            name.as_ref(),
            username.as_deref().map(fold).as_ref(),
            i64::from(image.is_some()),
            image.flatten().as_ref(),
            month_start
        )])
        .await
        .map_err(|error| {
            if error.repeats("auth_users.username") {
                TAKEN
            } else {
                error.into()
            }
        })?;
    if changed[0].is_empty() {
        return Err(SIGNED_OUT);
    }
    Ok(Response::ok(&json!({ "status": true })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewPassword {
    current_password: String,
    new_password: String,
    #[serde(default)]
    revoke_other_sessions: bool,
}

pub async fn change_password<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let input: NewPassword = request.json()?;
    check_new_password(&input.new_password)?;
    let (_, user) = confirm(request, context, &input.current_password).await?;
    let mut statements = vec![save_password(
        &user.id,
        &password::hash(context.deriver, &input.new_password).await?,
        context.now,
    )];
    if !input.revoke_other_sessions {
        context.db.run(statements).await?;
        return Ok(Response::ok(&json!({ "token": null, "user": user.json() })));
    }
    // This device gets another key too, in case somebody had copied the one it had.
    let session = Session::new(request, &user.id, context.now)?;
    statements.push(sql!(
        "DELETE FROM auth_sessions WHERE user_id = ?1",
        &user.id
    ));
    statements.push(session.insert());
    context.db.run(statements).await?;
    Ok(
        Response::ok(&json!({ "token": session.token, "user": user.json() }))
            .with("set-cookie", session.cookie(request, context.secret)?),
    )
}

fn save_password(user_id: &str, hash: &str, now: i64) -> Statement {
    sql!(
        "UPDATE auth_credentials SET password = ?2, updated_at = ?3
         WHERE user_id = ?1 AND provider_id = 'credential'",
        user_id,
        hash,
        now
    )
}

#[derive(Deserialize)]
struct OwnPassword {
    password: String,
}

/// Each one before the tables it points to. The user goes last.
const BELONGINGS: [&str; 16] = [
    "DELETE FROM debt_payments WHERE user_id = ?1",
    "DELETE FROM debts WHERE user_id = ?1",
    "DELETE FROM pocket_movements WHERE user_id = ?1",
    "DELETE FROM salary_parts WHERE user_id = ?1",
    "DELETE FROM salary_plans WHERE user_id = ?1",
    "DELETE FROM transfers WHERE user_id = ?1",
    "DELETE FROM recurring_transactions WHERE user_id = ?1",
    "DELETE FROM transactions WHERE user_id = ?1",
    "DELETE FROM pockets WHERE user_id = ?1",
    "DELETE FROM categories WHERE user_id = ?1",
    "DELETE FROM accounts WHERE user_id = ?1",
    "DELETE FROM quiet_days WHERE user_id = ?1",
    "DELETE FROM auth_recovery_codes WHERE user_id = ?1",
    "DELETE FROM auth_sessions WHERE user_id = ?1",
    "DELETE FROM auth_credentials WHERE user_id = ?1",
    "DELETE FROM auth_users WHERE id = ?1",
];

/// The user and everything they recorded: all of it or nothing. There is no way back.
pub async fn delete_user<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let OwnPassword { password } = request.json()?;
    let (_, user) = confirm(request, context, &password).await?;
    let statements = BELONGINGS.map(|text| sql!(text, &user.id)).into();
    context.db.run(statements).await?;
    Ok(
        Response::ok(&json!({ "success": true, "message": "User deleted" }))
            .with("set-cookie", cookie::erase(request)),
    )
}
