mod common_password;

use thiserror::Error;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;
use validator::{Validate, ValidationError};

use common_password::is_common;

use crate::shared::utils::length::{is_at_least, is_at_most};

/// In the words of Better Auth: the app looks at the code of each one, and writes its own.
#[derive(Debug, Error, PartialEq)]
pub enum UserError {
    #[error("Unauthorized")]
    SignedOut,
    #[error("Username is too short")]
    UsernameTooShort,
    #[error("Username is too long")]
    UsernameTooLong,
    #[error("Username is invalid")]
    InvalidUsername,
    #[error("Username is already taken. Please try another.")]
    UsernameTaken,
    #[error("Invalid name or image")]
    InvalidUser,
    #[error("Elige un día del 1 al 31.")]
    InvalidMonthStart,
    #[error("No fields to update")]
    NoChanges,
    #[error("Common password")]
    CommonPassword,
    #[error("Password too short")]
    PasswordTooShort,
    #[error("Password too long")]
    PasswordTooLong,
    #[error("Invalid password")]
    WrongPassword,
    #[error("Credential account not found")]
    NoPassword,
}

pub struct User {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub image: Option<String>,
    pub month_start: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// What someone changes of their user. What is `None` stays as it was.
#[derive(Validate)]
pub struct Changes {
    #[validate(custom(function = check_name))]
    pub name: Option<String>,
    pub username: Option<String>,
    /// `Some(None)` goes back to the initial.
    #[validate(custom(function = check_avatar))]
    pub image: Option<Option<String>>,
    #[validate(range(min = 1, max = 31))]
    pub month_start: Option<i64>,
}

fn check_name(name: &str) -> Result<(), ValidationError> {
    is_name(name)
        .then_some(())
        .ok_or(ValidationError::new("name"))
}

fn check_avatar(image: &str) -> Result<(), ValidationError> {
    is_avatar(image)
        .then_some(())
        .ok_or(ValidationError::new("avatar"))
}

impl Changes {
    pub fn check(&self) -> Result<(), UserError> {
        if let Err(wrong) = self.validate() {
            // They come without an order, and only one is told.
            return Err(if wrong.errors().contains_key("month_start") {
                UserError::InvalidMonthStart
            } else {
                UserError::InvalidUser
            });
        }
        if self.name.is_none()
            && self.username.is_none()
            && self.image.is_none()
            && self.month_start.is_none()
        {
            return Err(UserError::NoChanges);
        }
        Ok(())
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

pub fn check_username(username: &str) -> Result<(), UserError> {
    if !is_at_least(username, 3) {
        return Err(UserError::UsernameTooShort);
    }
    if !is_at_most(username, 30) {
        return Err(UserError::UsernameTooLong);
    }
    let folded = fold(username);
    let is_valid = !folded.is_empty()
        && folded.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        });
    if is_valid {
        Ok(())
    } else {
        Err(UserError::InvalidUsername)
    }
}

/// Without its spaces and accents it still has to be long enough, because that is what is saved.
/// Whoever already has a shorter one can still sign in.
pub fn check_new_username(username: &str) -> Result<(), UserError> {
    check_username(username)?;
    if !is_at_least(&fold(username), 3) {
        return Err(UserError::UsernameTooShort);
    }
    Ok(())
}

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
    !name.is_empty() && is_at_most(name, 60)
}

/// Whoever already has a common one can still sign in: it only stops new ones.
pub fn check_new_password(password: &str) -> Result<(), UserError> {
    check_not_common(password)?;
    check_both_lengths(password)
}

pub fn check_not_common(password: &str) -> Result<(), UserError> {
    if is_common(password) {
        return Err(UserError::CommonPassword);
    }
    Ok(())
}

pub fn check_both_lengths(password: &str) -> Result<(), UserError> {
    if !is_at_least(password, 8) {
        return Err(UserError::PasswordTooShort);
    }
    check_length(password)
}

/// The same limits for a password that is typed anywhere.
pub fn check_length(password: &str) -> Result<(), UserError> {
    if !is_at_most(password, 128) {
        return Err(UserError::PasswordTooLong);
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
        for short in ["a  ", "a\u{301}\u{301}"] {
            assert_eq!(check_new_username(short), Err(UserError::UsernameTooShort));
        }
        assert_eq!(check_new_username(" José "), Ok(()));
    }
}
