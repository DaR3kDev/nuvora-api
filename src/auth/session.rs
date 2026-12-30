use serde_json::{Value, json};

use super::user::{COLUMNS, User, user_columns};
use super::{cookie, random};
use crate::Context;
use crate::db::{Database, Row, Statement};
use crate::http::{Failure, Request, Response};
use crate::sql;
use crate::time::iso;

const DAY: i64 = 24 * 60 * 60_000;
/// Without being used. Each day of use starts it again.
const LASTS: i64 = 7 * DAY;

pub struct Session {
    pub id: String,
    pub token: String,
    pub user_id: String,
    pub expires_at: i64,
    pub address: String,
    pub user_agent: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Session {
    pub fn new(request: &Request, user_id: &str, now: i64) -> Result<Self, Failure> {
        Ok(Self {
            id: random::id()?,
            token: random::id()?,
            user_id: user_id.into(),
            expires_at: now + LASTS,
            address: request.address().unwrap_or_default(),
            user_agent: request.header("user-agent").unwrap_or_default().into(),
            created_at: now,
            updated_at: now,
        })
    }

    pub fn insert(&self) -> Statement {
        sql!(
            "INSERT INTO auth_sessions (id, token, user_id, expires_at, ip_address, user_agent, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            &self.id, &self.token, &self.user_id, self.expires_at, &self.address, &self.user_agent, self.created_at, self.updated_at
        )
    }

    pub fn cookie(&self, request: &Request, secret: &str) -> Result<String, Failure> {
        cookie::write(request, secret, &self.token, LASTS / 1000)
    }

    fn json(&self) -> Value {
        json!({
            "id": self.id, "token": self.token, "userId": self.user_id, "expiresAt": iso(self.expires_at),
            "ipAddress": self.address, "userAgent": self.user_agent,
            "createdAt": iso(self.created_at), "updatedAt": iso(self.updated_at),
        })
    }
}

pub fn query(token: &str, now: i64) -> Statement {
    sql!(
        concat!(
            "SELECT ", user_columns!(), ", s.id, s.expires_at, s.ip_address, s.user_agent, s.created_at, s.updated_at
             FROM auth_sessions s JOIN auth_users u ON u.id = s.user_id WHERE s.token = ?1 AND s.expires_at > ?2"
        ),
        token, now
    )
}

/// What `query` found.
pub fn read(rows: &[Row], token: String) -> Result<Option<(Session, User)>, Failure> {
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let user = User::read(row)?;
    let session = Session {
        id: row.text(COLUMNS)?.into(),
        token,
        user_id: user.id.clone(),
        expires_at: row.integer(COLUMNS + 1)?,
        address: row.maybe_text(COLUMNS + 2)?.unwrap_or_default().into(),
        user_agent: row.maybe_text(COLUMNS + 3)?.unwrap_or_default().into(),
        created_at: row.integer(COLUMNS + 4)?,
        updated_at: row.integer(COLUMNS + 5)?,
    };
    Ok(Some((session, user)))
}

/// Who is asking. It always looks in the database, so a session closed from another device ends now.
async fn find<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Option<(Session, User)>, Failure> {
    let Some(token) = cookie::read(request, context.secret)? else {
        return Ok(None);
    };
    let found = context.db.run(vec![query(&token, context.now)]).await?;
    read(&found[0], token)
}

pub async fn session<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let Some((mut session, user)) = find(request, context).await? else {
        let answer = Response::ok(&Value::Null);
        // One that no longer works is not sent again.
        let had_one = request
            .header("cookie")
            .is_some_and(|all| all.contains("session_token="));
        return Ok(if had_one {
            answer.with("set-cookie", cookie::erase(request))
        } else {
            answer
        });
    };
    // Written once a day, not each time.
    let is_old = session.expires_at - LASTS + DAY <= context.now;
    if is_old {
        session.expires_at = context.now + LASTS;
        session.updated_at = context.now;
        context
            .db
            .run(vec![sql!(
                "UPDATE auth_sessions SET expires_at = ?1, updated_at = ?2 WHERE id = ?3",
                session.expires_at,
                session.updated_at,
                &session.id
            )])
            .await?;
    }
    let answer = Response::ok(&json!({ "session": session.json(), "user": user.json() }));
    Ok(if is_old {
        answer.with("set-cookie", session.cookie(request, context.secret)?)
    } else {
        answer
    })
}

pub async fn sign_out<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    if let Some(token) = cookie::read(request, context.secret)? {
        context
            .db
            .run(vec![sql!(
                "DELETE FROM auth_sessions WHERE token = ?1",
                &token
            )])
            .await?;
    }
    Ok(Response::ok(&json!({ "success": true })).with("set-cookie", cookie::erase(request)))
}
