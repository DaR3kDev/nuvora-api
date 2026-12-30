use std::borrow::Cow;

use percent_encoding::percent_decode_str;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::db;

pub struct Request {
    pub method: String,
    /// `https://host`, without a path.
    pub origin: String,
    pub path: String,
    /// As it comes in the address, without the "?".
    pub query: String,
    /// With their names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// What comes in the address with a name, if it says something.
    pub fn asked(&self, name: &str) -> Option<String> {
        let (_, value) = self
            .query
            .split('&')
            .filter_map(|one| one.split_once('='))
            .find(|(key, _)| *key == name)?;
        let value = value.replace('+', " ");
        let value = percent_decode_str(&value).decode_utf8_lossy();
        (!value.is_empty()).then(|| value.into_owned())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn is_secure(&self) -> bool {
        self.origin.starts_with("https://")
    }

    /// Requiring JSON makes browsers ask first before writing from another site.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        if !self
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("application/json"))
        {
            return Err(Failure::code(
                415,
                "UNSUPPORTED_MEDIA_TYPE",
                "JSON expected",
            ));
        }
        serde_json::from_slice(&self.body)
            .map_err(|_| Failure::code(400, "VALIDATION_ERROR", "Invalid body"))
    }

    /// The address it comes from, which Cloudflare writes and nobody else can.
    /// A home has a whole range of the long ones, so they count as one.
    pub fn address(&self) -> Option<String> {
        match self.header("cf-connecting-ip")?.parse().ok()? {
            std::net::IpAddr::V4(address) => Some(address.to_string()),
            std::net::IpAddr::V6(address) => match address.to_ipv4_mapped() {
                Some(short) => Some(short.to_string()),
                None => {
                    let [a, b, c, d, ..] = address.segments();
                    Some(std::net::Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).to_string())
                }
            },
        }
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    pub fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            // Money of one person: neither the browser nor anything in between keeps a copy.
            headers: vec![
                ("content-type", "application/json".into()),
                ("cache-control", "no-store".into()),
            ],
            body: body.to_string(),
        }
    }

    pub fn ok(body: &Value) -> Self {
        Self::json(200, body)
    }

    pub fn with(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }
}

/// Why something was not done.
#[derive(Debug)]
pub enum Failure {
    /// For the app, which decides how to say it.
    Code {
        status: u16,
        code: &'static str,
        message: &'static str,
    },
    /// Already written for the person.
    Said {
        status: u16,
        error: Cow<'static, str>,
    },
    /// Milliseconds are not worth it: seconds to wait.
    TooMany { wait: i64 },
    /// Nothing the person can fix. It goes to the log, without their data.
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
            message,
        }
    }
}

impl From<db::Error> for Failure {
    fn from(error: db::Error) -> Self {
        Self::Broken(error.0)
    }
}

impl From<Failure> for Response {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Code {
                status,
                code,
                message,
            } => Self::json(status, &json!({ "code": code, "message": message })),
            Failure::Said { status, error } => Self::json(status, &json!({ "error": error })),
            Failure::TooMany { wait } => Self::json(
                429,
                &json!({ "message": "Too many requests. Please try again later." }),
            )
            .with("x-retry-after", wait.to_string()),
            Failure::Broken(reason) => {
                log(&reason);
                Self::json(500, &json!({ "error": "No se pudo acceder a tus datos." }))
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn log(text: &str) {
    ::worker::console_error!("{text}");
}

#[cfg(not(target_arch = "wasm32"))]
fn log(text: &str) {
    eprintln!("{text}");
}
