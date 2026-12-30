use serde::Deserialize;
use serde_json::json;

use super::attempts::{self, SIGN_UP};
use super::common_password::is_common;
use super::session::Session;
use super::user::{User, check_length, check_username, fold, is_email};
use super::{password, random};
use crate::Context;
use crate::db::{Database, Statement};
use crate::http::{Failure, Request, Response};
use crate::sql;

const TAKEN: Failure = Failure::code(
    400,
    "USERNAME_IS_ALREADY_TAKEN",
    "Username is already taken. Please try another.",
);
const EMAIL_TAKEN: Failure = Failure::code(
    422,
    "USER_ALREADY_EXISTS_USE_ANOTHER_EMAIL",
    "User already exists. Use another email.",
);

const CATEGORIES: [(&str, &str, &str); 9] = [
    ("Salario", "income", "work"),
    ("Otros ingresos", "income", "savings"),
    ("Mercado", "expense", "cart"),
    ("Restaurantes", "expense", "food"),
    ("Transporte", "expense", "transport"),
    ("Vivienda", "expense", "home"),
    ("Servicios", "expense", "bills"),
    ("Salud", "expense", "health"),
    ("Otros gastos", "expense", "other"),
];

#[derive(Deserialize)]
struct Input {
    name: String,
    username: Option<String>,
    email: String,
    password: String,
}

pub async fn sign_up<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let Context { db, now, .. } = *context;
    let input: Input = request.json()?;
    let username = input.username.as_deref().map(fold);
    let email = input.email.to_lowercase();
    let answers = db
        .run(vec![
            attempts::forget_old(now),
            attempts::count(&attempts::address_key(request), &SIGN_UP, now),
            sql!(
                "SELECT username IS ?1 FROM auth_users WHERE username = ?1 OR email = ?2",
                username.as_ref(),
                &email
            ),
        ])
        .await?;
    attempts::check(&answers[1], &SIGN_UP, now)?;
    if is_common(&input.password) {
        return Err(Failure::code(400, "COMMON_PASSWORD", "Common password"));
    }
    if let Some(username) = &input.username {
        check_username(username).map_err(|(code, message)| Failure::code(400, code, message))?;
    }
    if !is_email(&input.email) {
        return Err(Failure::code(400, "INVALID_EMAIL", "Invalid email"));
    }
    if input.password.encode_utf16().count() < 8 {
        return Err(Failure::code(
            400,
            "PASSWORD_TOO_SHORT",
            "Password too short",
        ));
    }
    check_length(&input.password)?;
    let name = input.name.trim();
    if name.is_empty() || name.encode_utf16().count() > 60 {
        return Err(Failure::code(400, "INVALID_USER", "Invalid name or image"));
    }
    if let Some(row) = answers[2].first() {
        return Err(if row.integer(0)? == 1 {
            TAKEN
        } else {
            EMAIL_TAKEN
        });
    }

    let user = User {
        id: random::id()?,
        name: input.name,
        username,
        email,
        email_verified: false,
        image: None,
        month_start: 1,
        created_at: now,
        updated_at: now,
    };
    let session = Session::new(request, &user.id, now)?;
    let mut statements = vec![
        sql!(
            "INSERT INTO auth_users (id, name, username, email, email_verified, month_start, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, 1, ?5, ?5)",
            &user.id, &user.name, user.username.as_ref(), &user.email, now
        ),
        sql!(
            "INSERT INTO auth_credentials (id, user_id, account_id, provider_id, password, created_at, updated_at)
             VALUES (?1, ?2, ?2, 'credential', ?3, ?4, ?4)",
            &random::id()?, &user.id, &password::hash(&input.password)?, now
        ),
        session.insert(),
    ];
    statements.extend(first_records(&user.id)?);
    // Two people asking for the same name at once: only one gets it.
    db.run(statements).await.map_err(|error| {
        if error.repeats("auth_users.username") {
            TAKEN
        } else if error.repeats("auth_users.email") {
            EMAIL_TAKEN
        } else {
            error.into()
        }
    })?;
    Ok(
        Response::ok(&json!({ "token": session.token, "user": user.json() }))
            .with("set-cookie", session.cookie(request, context.secret)?),
    )
}

/// Records saved before sign-in existed have no owner: the first user to register keeps them. The
/// others get the starting categories.
fn first_records(user_id: &str) -> Result<Vec<Statement>, Failure> {
    let categories = CATEGORIES
        .map(|(name, kind, icon)| random::uuid().map(|id| json!([id, name, kind, icon])))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    Ok(vec![
        sql!(
            "UPDATE accounts SET user_id = ?1 WHERE user_id IS NULL",
            user_id
        ),
        sql!(
            "UPDATE transactions SET user_id = ?1 WHERE user_id IS NULL",
            user_id
        ),
        sql!(
            "UPDATE categories SET user_id = ?1 WHERE user_id IS NULL",
            user_id
        ),
        sql!(
            "INSERT INTO categories (id, name, type, icon, user_id)
             SELECT value ->> 0, value ->> 1, value ->> 2, value ->> 3, ?1 FROM json_each(?2)
             WHERE NOT EXISTS (SELECT 1 FROM categories WHERE user_id = ?1)",
            user_id,
            &json!(categories).to_string()
        ),
    ])
}
