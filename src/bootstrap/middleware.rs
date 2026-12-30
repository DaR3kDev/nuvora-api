//! What every request goes through before its route, whether it comes from a phone or from a page.

use std::time::Duration;

use axum::extract::{MatchedPath, Request as Incoming, State};
use axum::http::{HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response as Outgoing};
use send_wrapper::SendWrapper;
use tower_http::cors::CorsLayer;

use super::state::Shared;
use crate::infrastructure::database::Database;
use crate::infrastructure::security::cookie;
use crate::shared::utils::digest;
use crate::shared::{Failure, Request, Response};

/// How the app says that it is not a browser. No page can use it as its own address.
const APP: &str = "nuvora://";

/// Who counts for the limit of requests: the session, if this server signed it, or else the address.
/// Many phones share one, so whoever is signed in does not pay for the others.
fn sender_of(request: &Request, secret: &str) -> String {
    match cookie::read(request, secret) {
        Ok(Some(token)) => format!("session:{}", digest(&token)),
        _ => format!("address:{}", request.address().unwrap_or_default()),
    }
}

pub async fn check<D: Database + 'static>(
    State(context): State<Shared<D>>,
    incoming: Incoming,
    next: Next,
) -> Outgoing {
    let (parts, body) = incoming.into_parts();
    let request = Request::new(&parts);
    let sender = sender_of(&request, &context.secret);
    let origin = check_origin(&request, &context.web);
    // Before reading or asking anything else, which is what costs.
    let is_allowed = SendWrapper::new(async move { context.limiter.allows(sender).await }).await;
    if !is_allowed {
        tracing::warn!("Somebody asks too much");
        return Response::too_fast(&request).into_response();
    }
    if let Err(failure) = origin {
        tracing::warn!(reason = %failure, "A request from another page");
        return failure.into_response();
    }
    // As it is written in the routes: the ids of the person do not go to the log.
    let path = parts.extensions.get::<MatchedPath>().cloned();
    let answer = next.run(Incoming::from_parts(parts, body)).await;
    if answer.status().is_server_error() {
        let path = path.as_ref().map_or("unknown", MatchedPath::as_str);
        tracing::error!(method = %request.method, path, "The request failed");
    }
    answer
}

/// Another page could write in the name of whoever is signed in here.
fn check_origin(request: &Request, web: &[String]) -> Result<(), Failure> {
    const MISSING: Failure = Failure::code(403, "MISSING_OR_NULL_ORIGIN", "Missing or null Origin");
    if matches!(request.method.as_str(), "GET" | "HEAD") {
        return Ok(());
    }
    let from = request
        .header("origin")
        .or_else(|| request.header("expo-origin"));
    // Only browsers write this one, and no page can change it.
    let is_from_another = request
        .header("sec-fetch-site")
        .is_some_and(|site| !matches!(site, "same-origin" | "none"));
    match from {
        Some(from) if from == request.origin || web.iter().any(|one| one == from) => Ok(()),
        // From a browser it would be a page that says that it is the app.
        Some(APP) if !is_from_another => Ok(()),
        Some(_) => Err(Failure::code(403, "INVALID_ORIGIN", "Invalid origin")),
        None if is_from_another => Err(MISSING),
        None if request.header("cookie").is_none() => Ok(()),
        // The app of version 2 does not say it here. Browsers always do, and ask before a DELETE.
        None if !request.is_auth() => Ok(()),
        None => Err(MISSING),
    }
}

/// Lets the pages of those addresses read the answers, with the session of the person. The browser
/// hides them from any other.
pub fn cors(web: &[String]) -> CorsLayer {
    let web: Vec<HeaderValue> = web.iter().filter_map(|one| one.parse().ok()).collect();
    CorsLayer::new()
        .allow_origin(web)
        .allow_credentials(true)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE])
        .expose_headers([header::RETRY_AFTER])
        .max_age(Duration::from_secs(60 * 60))
}

/// The browser uses only HTTPS, does not guess what a file is, puts it inside no other page and
/// tells nobody which address it came from.
const PROTECTION: [(&str, &str); 7] = [
    ("strict-transport-security", "max-age=31536000"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-resource-policy", "same-origin"),
    ("cross-origin-opener-policy", "same-origin"),
    (
        "permissions-policy",
        "camera=(), geolocation=(), microphone=(), payment=()",
    ),
];

pub async fn protect(mut answer: Outgoing) -> Outgoing {
    let headers = answer.headers_mut();
    for (name, value) in PROTECTION {
        headers.insert(name, HeaderValue::from_static(value));
    }
    answer
}
