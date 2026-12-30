//! Every answer goes out through here, so all of them look the same.

use axum::http::{HeaderValue, StatusCode, header::HeaderName};
use axum::response::IntoResponse;
use serde_json::{Value, json};

use super::{Failure, Request};

/// What is not a page loads and runs nothing.
pub const NO_PAGE: &str = "default-src 'none'; frame-ancestors 'none'";

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    pub fn json(status: u16, body: &Value) -> Self {
        // Money of one person: neither the browser nor anything in between keeps a copy.
        Self::new(
            status,
            "application/json",
            NO_PAGE,
            "no-store",
            body.to_string(),
        )
    }

    /// `policy` is what a browser lets it load and run.
    pub fn new(status: u16, kind: &str, policy: &str, cache: &str, body: String) -> Self {
        Self {
            status,
            headers: vec![
                ("content-type", kind.into()),
                ("cache-control", cache.into()),
                ("content-security-policy", policy.into()),
            ],
            body,
        }
    }

    /// For who asks too much in a minute, whatever they ask.
    pub fn too_fast(request: &Request) -> Self {
        const MINUTE: i64 = 60;
        if request.is_auth() {
            return Failure::TooMany { wait: MINUTE }.into();
        }
        let error = "Van demasiadas peticiones seguidas. Espera un minuto.";
        Self::from(Failure::said(429, error)).with("retry-after", MINUTE.to_string())
    }

    pub fn ok(body: &Value) -> Self {
        Self::json(200, body)
    }

    pub fn with(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }
}

impl From<Failure> for Response {
    fn from(failure: Failure) -> Self {
        match &failure {
            Failure::Code {
                status,
                code,
                message,
            } => Self::json(*status, &json!({ "code": code, "message": message })),
            Failure::Said { status, error } => Self::json(*status, &json!({ "error": error })),
            Failure::TooMany { wait } => Self::json(
                429,
                &json!({ "message": "Too many requests. Please try again later." }),
            )
            // The first one is the standard, and the other the one of Better Auth.
            .with("retry-after", wait.to_string())
            .with("x-retry-after", wait.to_string()),
            Failure::Database(_) | Failure::Broken(_) => {
                tracing::error!(reason = %failure, "Something broke");
                Self::json(500, &json!({ "error": "No se pudo acceder a tus datos." }))
            }
        }
    }
}

impl IntoResponse for Response {
    fn into_response(self) -> axum::response::Response {
        let mut answer = self.body.into_response();
        *answer.status_mut() =
            StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let headers = answer.headers_mut();
        headers.clear();
        for (name, value) in self.headers {
            if let Ok(value) = HeaderValue::from_str(&value) {
                headers.append(HeaderName::from_static(name), value);
            }
        }
        answer
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> axum::response::Response {
        Response::from(self).into_response()
    }
}
