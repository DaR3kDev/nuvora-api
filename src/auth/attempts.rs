//! Guessing a password takes many attempts. They are counted by address and by user, in the database:
//! every copy of the server has its own memory.

use sha2::{Digest, Sha256};

use super::password::hex;
use crate::db::{Row, Statement, Value};
use crate::http::{Failure, Request};
use crate::sql;

const MINUTE: i64 = 60_000;

pub struct Limit {
    pub window: i64,
    pub max: i64,
}

/// Whoever forgot their password needs a few.
pub const PASSWORD: Limit = Limit {
    window: 5 * MINUTE,
    max: 10,
};
pub const SIGN_UP: Limit = Limit {
    window: 60 * MINUTE,
    max: 10,
};
/// For who tries the same user from many addresses.
pub const USER: Limit = Limit {
    window: 60 * MINUTE,
    max: 20,
};

/// The longest of the ones above. Older counts are no longer needed.
const LONGEST: i64 = 60 * MINUTE;

/// Those of all without an address go together: Cloudflare always writes it.
pub fn address_key(request: &Request) -> String {
    let path = request.path.trim_start_matches("/api/auth");
    format!(
        "{}|{path}",
        request.address().as_deref().unwrap_or("no-trusted-ip")
    )
}

/// Hashed, because some people write their password where the username goes.
pub fn user_key(name: &str) -> String {
    format!("user:{}", hex(&Sha256::digest(name)))
}

/// Counted before looking at the password, and in one step: many at once do not slip through.
/// Going on trying does not make the wait longer.
pub fn count(key: &str, limit: &Limit, now: i64) -> Statement {
    sql!(
        "INSERT INTO auth_rate_limits (id, key, count, last_request) VALUES (?1, ?1, 1, ?2)
         ON CONFLICT (key) DO UPDATE SET
           count = CASE WHEN last_request <= ?3 THEN 1 ELSE count + 1 END,
           last_request = CASE WHEN last_request <= ?3 OR count < ?4 THEN ?2 ELSE last_request END
         RETURNING count, last_request",
        key,
        now,
        now - limit.window,
        limit.max
    )
}

pub fn forget_old(now: i64) -> Statement {
    sql!(
        "DELETE FROM auth_rate_limits WHERE last_request < ?1",
        now - LONGEST
    )
}

pub fn forget(key: &str) -> Statement {
    sql!(
        "DELETE FROM auth_rate_limits WHERE key = ?1",
        Value::from(key)
    )
}

pub fn check(rows: &[Row], limit: &Limit, now: i64) -> Result<(), Failure> {
    let row = rows
        .first()
        .ok_or_else(|| Failure::Broken("The attempt was not counted".into()))?;
    if row.integer(0)? <= limit.max {
        return Ok(());
    }
    let wait = row.integer(1)? + limit.window - now;
    Err(Failure::TooMany {
        wait: (wait + 999) / 1000,
    })
}
