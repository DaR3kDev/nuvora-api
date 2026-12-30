//! Guessing a password takes many attempts. They are counted by address and by user, in the database:
//! every copy of the server has its own memory.

use super::AuthError;
use crate::shared::utils::digest;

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
pub const LONGEST: i64 = 60 * MINUTE;

/// Hashed, because some people write their password where the username goes.
pub fn user_key(name: &str) -> String {
    format!("user:{}", digest(name))
}

/// The ones that count now.
pub struct Attempts {
    pub count: i64,
    pub last: i64,
}

impl Limit {
    pub fn check(&self, attempts: Attempts, now: i64) -> Result<(), AuthError> {
        if attempts.count <= self.max {
            return Ok(());
        }
        let wait = attempts.last + self.window - now;
        Err(AuthError::TooMany {
            wait: (wait + 999) / 1000,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_is_never_shorter_than_what_is_left() {
        let wait = |count, now| match PASSWORD.check(Attempts { count, last: 0 }, now) {
            Ok(()) => None,
            Err(AuthError::TooMany { wait }) => Some(wait),
            Err(other) => panic!("{other}"),
        };
        assert_eq!(wait(PASSWORD.max, 0), None);
        for (now, seconds) in [(0, 300), (1, 300), (1000, 299), (299_999, 1)] {
            assert_eq!(wait(PASSWORD.max + 1, now), Some(seconds), "{now}");
        }
    }

    #[test]
    fn no_count_is_forgotten_before_its_time() {
        for limit in [PASSWORD, SIGN_UP, USER] {
            assert!(limit.window <= LONGEST);
        }
    }
}
