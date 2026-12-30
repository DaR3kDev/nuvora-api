use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::common_password::is_common;
use crate::db::{Error, Row};
use crate::http::Failure;
use crate::time::iso;

/// The columns that `User::read` expects, in its order.
macro_rules! user_columns {
    () => {
        "u.id, u.name, u.username, u.email, u.email_verified, u.image, u.month_start, u.created_at, u.updated_at"
    };
}
pub(super) use user_columns;
pub const COLUMNS: usize = 9;

pub struct User {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub email: String,
    pub email_verified: bool,
    pub image: Option<String>,
    pub month_start: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl User {
    pub fn read(row: &Row) -> Result<Self, Error> {
        Ok(Self {
            id: row.text(0)?.into(),
            name: row.text(1)?.into(),
            username: row.maybe_text(2)?.map(Into::into),
            email: row.text(3)?.into(),
            email_verified: row.integer(4)? != 0,
            image: row.maybe_text(5)?.map(Into::into),
            month_start: row.integer(6)?,
            created_at: row.integer(7)?,
            updated_at: row.integer(8)?,
        })
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "username": self.username, "email": self.email,
            "emailVerified": self.email_verified, "image": self.image, "monthStart": self.month_start,
            "createdAt": iso(self.created_at), "updatedAt": iso(self.updated_at),
        })
    }
}

/// Without accents or capitals, so "José" and "jose" are the same person.
pub fn fold(username: &str) -> String {
    username
        .trim()
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect::<String>()
        .to_lowercase()
}

/// Never has an "@", which tells it apart from an email.
pub fn check_username(username: &str) -> Result<(), (&'static str, &'static str)> {
    match username.encode_utf16().count() {
        ..3 => return Err(("USERNAME_TOO_SHORT", "Username is too short")),
        31.. => return Err(("USERNAME_TOO_LONG", "Username is too long")),
        _ => {}
    }
    let folded = fold(username);
    let is_valid = !folded.is_empty()
        && folded.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        });
    if is_valid {
        Ok(())
    } else {
        Err(("INVALID_USERNAME", "Username is invalid"))
    }
}

pub fn is_email(text: &str) -> bool {
    let Some((name, host)) = text.split_once('@') else {
        return false;
    };
    let name_is_valid = !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with(['.', '\''])
        && !text.contains("..")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_'+-.".contains(&byte));
    let Some((rest, end)) = host.rsplit_once('.') else {
        return false;
    };
    name_is_valid
        && end.len() >= 2
        && end.bytes().all(|byte| byte.is_ascii_alphabetic())
        && rest.split('.').all(|part| {
            part.starts_with(|first: char| first.is_ascii_alphanumeric())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

pub const TAKEN: Failure = Failure::code(
    400,
    "USERNAME_IS_ALREADY_TAKEN",
    "Username is already taken. Please try another.",
);

/// The drawings to choose from. Each account keeps the name of one, or none for the initial.
const AVATARS: &str = "rabbit deer cat dog fox bear owl frog penguin mountain sunset beach night
forest plant rocket bike ball music coffee star camera book balloon";

pub fn is_avatar(image: &str) -> bool {
    image
        .strip_prefix("symbol:")
        .is_some_and(|name| AVATARS.split_whitespace().any(|known| known == name))
}

pub fn is_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.encode_utf16().count() <= 60
}

/// Whoever already has a common one can still sign in: it only stops new ones.
pub fn check_new_password(password: &str) -> Result<(), Failure> {
    if is_common(password) {
        return Err(Failure::code(400, "COMMON_PASSWORD", "Common password"));
    }
    check_both_lengths(password)
}

pub fn check_both_lengths(password: &str) -> Result<(), Failure> {
    if password.encode_utf16().count() < 8 {
        return Err(Failure::code(
            400,
            "PASSWORD_TOO_SHORT",
            "Password too short",
        ));
    }
    check_length(password)
}

/// The same limits for a password that is typed anywhere.
pub fn check_length(password: &str) -> Result<(), Failure> {
    if password.encode_utf16().count() > 128 {
        return Err(Failure::code(400, "PASSWORD_TOO_LONG", "Password too long"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_users_apart_like_the_app() {
        assert_eq!(fold("  José.Ñandú "), "jose.nandu");
        assert!(check_username("josé_9").is_ok());
        for wrong in [
            "ab",
            "con espacio",
            "ana@casa",
            "   ",
            &"a".repeat(31),
            "ana😀",
        ] {
            assert!(check_username(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn knows_an_email() {
        for right in [
            "ana@casa.co",
            "a.b+c@sub.casa-1.com",
            "0b9f-1@nuvora.invalid",
        ] {
            assert!(is_email(right), "{right}");
        }
        for wrong in [
            "ana",
            "@casa.co",
            "ana@casa",
            "a..b@casa.co",
            ".a@casa.co",
            "a.@casa.co",
            "a@-casa.co",
            "a b@casa.co",
            "a@b@casa.co",
            "a@casa.c",
        ] {
            assert!(!is_email(wrong), "{wrong}");
        }
    }
}
