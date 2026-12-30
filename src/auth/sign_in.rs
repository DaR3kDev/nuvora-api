use serde::Deserialize;
use serde_json::json;

use super::attempts::{self, PASSWORD, USER};
use super::password;
use super::session::Session;
use super::user::{COLUMNS, User, check_length, check_username, fold, is_email, user_columns};
use crate::Context;
use crate::db::{Database, Statement};
use crate::http::{Failure, Request, Response};
use crate::sql;

#[derive(Deserialize)]
struct WithUsername {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct WithEmail {
    email: String,
    password: String,
}

pub async fn sign_in_with_username<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let WithUsername { username, password } = request.json()?;
    const WRONG: Failure = Failure::code(
        401,
        "INVALID_USERNAME_OR_PASSWORD",
        "Invalid username or password",
    );
    let name = fold(&username);
    let query = sql!(
        concat!("SELECT ", user_columns!(), ", c.password FROM auth_users u
                 JOIN auth_credentials c ON c.user_id = u.id AND c.provider_id = 'credential' WHERE u.username = ?1"),
        &name
    );
    let is_known = sql!(
        "SELECT 1 FROM auth_sessions s JOIN auth_users u ON u.id = s.user_id
         WHERE u.username = ?1 AND s.ip_address = ?2 AND s.expires_at > ?3 LIMIT 1",
        &name,
        request.address().as_ref(),
        context.now
    );
    let check = || {
        if username.is_empty() || password.is_empty() {
            return Err(WRONG);
        }
        check_username(&username).map_err(|(code, message)| Failure::code(422, code, message))
    };
    sign_in(
        request,
        context,
        Attempt {
            name: &name,
            password: &password,
            query,
            is_known,
        },
        check,
        WRONG,
    )
    .await
}

/// For who registered before there were usernames.
pub async fn sign_in_with_email<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let WithEmail { email, password } = request.json()?;
    const WRONG: Failure = Failure::code(
        401,
        "INVALID_EMAIL_OR_PASSWORD",
        "Invalid email or password",
    );
    let name = email.to_lowercase();
    let query = sql!(
        concat!("SELECT ", user_columns!(), ", c.password FROM auth_users u
                 JOIN auth_credentials c ON c.user_id = u.id AND c.provider_id = 'credential' WHERE u.email = ?1"),
        &name
    );
    let is_known = sql!(
        "SELECT 1 FROM auth_sessions s JOIN auth_users u ON u.id = s.user_id
         WHERE u.email = ?1 AND s.ip_address = ?2 AND s.expires_at > ?3 LIMIT 1",
        &name,
        request.address().as_ref(),
        context.now
    );
    let check = || {
        if is_email(&email) {
            Ok(())
        } else {
            Err(Failure::code(400, "INVALID_EMAIL", "Invalid email"))
        }
    };
    sign_in(
        request,
        context,
        Attempt {
            name: &name,
            password: &password,
            query,
            is_known,
        },
        check,
        WRONG,
    )
    .await
}

struct Attempt<'a> {
    name: &'a str,
    password: &'a str,
    /// The user and the hash of their password.
    query: Statement,
    /// Whether they are already inside from there: nobody far away can leave them out of their home.
    is_known: Statement,
}

async fn sign_in<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
    attempt: Attempt<'_>,
    check: impl FnOnce() -> Result<(), Failure>,
    wrong: Failure,
) -> Result<Response, Failure> {
    let Context { db, now, .. } = *context;
    let user_key = attempts::user_key(attempt.name);
    let mut answers = db
        .run(vec![
            attempts::forget_old(now),
            attempts::count(&attempts::address_key(request), &PASSWORD, now),
            // A user who does not exist is counted too, or the answer would tell who does.
            attempts::count(&user_key, &USER, now),
            attempt.is_known,
            attempt.query,
        ])
        .await?
        .into_iter()
        .skip(1);
    let mut next = || answers.next().unwrap_or_default();
    attempts::check(&next(), &PASSWORD, now)?;
    let by_user = attempts::check(&next(), &USER, now);
    if by_user.is_err() && next().is_empty() {
        return Err(Failure::code(
            429,
            "TOO_MANY_ATTEMPTS",
            "Too many attempts for this user",
        ));
    } else if by_user.is_ok() {
        next();
    }
    check()?;
    check_length(attempt.password)?;

    let Some(row) = next().into_iter().next() else {
        // It takes the same as a wrong password, so the time does not tell who has an account.
        password::hash(context.deriver, attempt.password).await?;
        return Err(wrong);
    };
    let is_right = match row.maybe_text(COLUMNS)? {
        Some(hash) => password::is_right(context.deriver, hash, attempt.password).await?,
        None => false,
    };
    if !is_right {
        return Err(wrong);
    }
    let user = User::read(&row)?;
    let session = Session::new(request, &user.id, now)?;
    // Whoever got in was right: the next mistakes start again from zero.
    db.run(vec![attempts::forget(&user_key), session.insert()])
        .await?;
    Ok(
        Response::ok(&json!({ "redirect": false, "token": session.token, "user": user.json() }))
            .with("set-cookie", session.cookie(request, context.secret)?),
    )
}
