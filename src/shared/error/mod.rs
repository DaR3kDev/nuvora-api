use std::borrow::Cow;

use crate::infrastructure::database;

/// Why something was not done.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    /// For the app, which decides how to say it.
    #[error("{code}")]
    Code {
        status: u16,
        code: &'static str,
        message: Cow<'static, str>,
    },
    /// Already written for the person.
    #[error("{error}")]
    Said {
        status: u16,
        error: Cow<'static, str>,
    },
    /// Milliseconds are not worth it: seconds to wait.
    #[error("too many, wait {wait} s")]
    TooMany { wait: i64 },
    /// Nothing the person can fix. This and the next one go to the log, without their data.
    #[error(transparent)]
    Database(#[from] database::Error),
    #[error("{0}")]
    Broken(String),
}

impl Failure {
    pub const SIGNED_OUT: Self = Self::said(401, "Tu sesión terminó. Vuelve a entrar.");

    pub const fn said(status: u16, error: &'static str) -> Self {
        Self::Said {
            status,
            error: Cow::Borrowed(error),
        }
    }

    /// Like `said`, with something of theirs in the text.
    pub fn told(status: u16, error: String) -> Self {
        Self::Said {
            status,
            error: Cow::Owned(error),
        }
    }

    pub const fn code(status: u16, code: &'static str, message: &'static str) -> Self {
        Self::Code {
            status,
            code,
            message: Cow::Borrowed(message),
        }
    }

    /// Like `code`, with the text of an error.
    pub fn coded(status: u16, code: &'static str, message: String) -> Self {
        Self::Code {
            status,
            code,
            message: Cow::Owned(message),
        }
    }

    /// The same reason, when the place where it happens calls for another status.
    pub fn with_status(mut self, new: u16) -> Self {
        if let Self::Code { status, .. } | Self::Said { status, .. } = &mut self {
            *status = new;
        }
        self
    }
}
