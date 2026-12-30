//! There is no email to send a link to. Instead, each user keeps a code that changes a forgotten
//! password once. It is shown when it is created, and only its hash is saved.

use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::account::confirm;
use super::attempts::{self, PASSWORD};
use super::password::{self, hex};
use super::random;
use super::session::Session;
use super::user::{check_new_password, fold};
use crate::Context;
use crate::db::Database;
use crate::http::{Failure, Request, Response};
use crate::sql;

/// Without I, L, O or U, which are easy to mistake for others when copied by hand.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LENGTH: usize = 16;

/// The same answer for a user who does not exist and for a wrong code.
const NO_MATCH: Failure = Failure::code(
    401,
    "INVALID_RECOVERY_CODE",
    "Invalid user or recovery code",
);

/// Eighty random bits, in groups of four: "7KQ2-M9XA-…".
fn new_code() -> Result<String, Failure> {
    let mut code = String::with_capacity(LENGTH + 3);
    for (place, byte) in random::bytes::<LENGTH>()?.into_iter().enumerate() {
        if place > 0 && place % 4 == 0 {
            code.push('-');
        }
        // 32 letters fit exactly in a byte, so all of them are equally likely.
        code.push(LETTERS[usize::from(byte % 32)].into());
    }
    Ok(code)
}

/// As it is compared: whoever types it can skip the hyphens or confuse an O with a zero.
fn fold_code(code: &str) -> String {
    code.to_uppercase()
        .chars()
        .filter(|letter| !letter.is_whitespace() && *letter != '-')
        .map(|letter| match letter {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        })
        .collect()
}

/// A plain hash is enough: the code is random and far too long to guess.
fn hash_of(code: &str) -> String {
    hex(&Sha256::digest(fold_code(code)))
}

#[derive(Deserialize)]
struct OwnPassword {
    password: String,
}

/// A new code, which replaces the previous one.
pub async fn new_recovery_code<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let OwnPassword { password } = request.json()?;
    let (_, user) = confirm(request, context, &password).await?;
    let code = new_code()?;
    context
        .db
        .run(vec![sql!(
            "INSERT INTO auth_recovery_codes (user_id, hash, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id) DO UPDATE SET hash = excluded.hash, created_at = excluded.created_at",
            &user.id,
            &hash_of(&code),
            context.now
        )])
        .await?;
    Ok(Response::ok(&json!({ "code": code })))
}

#[derive(Deserialize)]
struct Forgotten {
    user: String,
    code: String,
    password: String,
}

/// Changes the password, closes every session, opens one here and gives the next code.
pub async fn recover<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let Context { db, now, .. } = *context;
    let input: Forgotten = request.json()?;
    let name = input.user.trim();
    let folded = fold_code(&input.code);
    if name.is_empty()
        || folded.len() != LENGTH
        || !folded.bytes().all(|letter| LETTERS.contains(&letter))
    {
        return Err(Failure::code(400, "VALIDATION_ERROR", "Invalid body"));
    }
    check_new_password(&input.password)?;
    // A username never has an "@".
    let (username, email) = if name.contains('@') {
        (None, Some(name.to_lowercase()))
    } else {
        (Some(fold(name)), None)
    };
    let used = hash_of(&input.code);
    let answers = db
        .run(vec![
            attempts::forget_old(now),
            attempts::count(&attempts::address_key(request), &PASSWORD, now),
            sql!(
                "SELECT u.id FROM auth_users u JOIN auth_recovery_codes r ON r.user_id = u.id
                 WHERE (u.username = ?1 OR u.email = ?2) AND r.hash = ?3",
                username.as_ref(),
                email.as_ref(),
                &used
            ),
        ])
        .await?;
    attempts::check(&answers[1], &PASSWORD, now)?;
    let user_id = answers[2].first().ok_or(NO_MATCH)?.text(0)?;

    let code = new_code()?;
    let next = hash_of(&code);
    let session = Session::new(request, user_id, now)?;
    let answers = db
        .run(vec![
            // Replacing it is what uses it up: of two at once, only one finds it. The other one does
            // not find its next code below, so it changes nothing.
            sql!(
                "UPDATE auth_recovery_codes SET hash = ?3, created_at = ?4
                 WHERE user_id = ?1 AND hash = ?2 RETURNING user_id",
                user_id,
                &used,
                &next,
                now
            ),
            sql!(
                "UPDATE auth_credentials SET password = ?3, updated_at = ?4
                 WHERE user_id = ?1 AND provider_id = 'credential'
                   AND EXISTS (SELECT 1 FROM auth_recovery_codes WHERE user_id = ?1 AND hash = ?2)",
                user_id,
                &next,
                &password::hash(context.deriver, &input.password).await?,
                now
            ),
            session.insert(),
            // All but the new one or, if the code had been used, only the new one.
            sql!(
                "DELETE FROM auth_sessions WHERE user_id = ?1 AND (id = ?3) <>
                   EXISTS (SELECT 1 FROM auth_recovery_codes WHERE user_id = ?1 AND hash = ?2)",
                user_id,
                &next,
                &session.id
            ),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(NO_MATCH);
    }
    Ok(Response::ok(&json!({ "code": code }))
        .with("set-cookie", session.cookie(request, context.secret)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_can_be_typed_in_many_ways() {
        let code = new_code().unwrap();
        assert_eq!(code.len(), 19);
        assert_ne!(code, new_code().unwrap());
        assert_eq!(
            hash_of(&code),
            hash_of(&code.to_lowercase().replace('-', " "))
        );
        assert_eq!(fold_code("o0i1-lL aB"), "001111AB");
    }
}
