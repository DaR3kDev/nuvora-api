use serde_json::json;

use crate::Context;
use crate::auth::{self, devices};
use crate::caller::Caller;
use crate::db::Database;
use crate::http::{Failure, Request, Response};
use crate::records::{accounts, categories, transactions, transfers};

/// How the app says that it is not a browser. No page can use it as its own address.
const APP: &str = "nuvora://";

pub async fn answer<D: Database>(request: &Request, context: &Context<'_, D>) -> Response {
    route(request, context).await.unwrap_or_else(Response::from)
}

async fn route<D: Database>(
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let method = request.method.as_str();
    if method != "GET" {
        check_origin(request)?;
    }
    match (method, request.path.as_str()) {
        ("GET", "/api/auth/ok") => Ok(Response::ok(&json!({ "ok": true }))),
        ("GET", "/api/auth/get-session") => auth::session(request, context).await,
        ("POST", "/api/auth/sign-in/username") => {
            auth::sign_in_with_username(request, context).await
        }
        ("POST", "/api/auth/sign-in/email") => auth::sign_in_with_email(request, context).await,
        ("POST", "/api/auth/sign-up/email") => auth::sign_up(request, context).await,
        ("POST", "/api/auth/sign-out") => auth::sign_out(request, context).await,
        ("POST", "/api/auth/sign-in/recovery") => auth::recover(request, context).await,
        ("POST", "/api/auth/recovery-code") => auth::new_recovery_code(request, context).await,
        ("POST", "/api/auth/update-user") => auth::update_user(request, context).await,
        ("POST", "/api/auth/change-password") => auth::change_password(request, context).await,
        ("POST", "/api/auth/delete-user") => auth::delete_user(request, context).await,
        ("GET", "/api/devices") => devices::list(request, context).await,
        ("DELETE", "/api/devices") => devices::close_others(request, context).await,
        ("DELETE", path) if let Some(id) = path.strip_prefix("/api/devices/") => {
            devices::close(request, context, id).await
        }
        (_, path) if path.starts_with("/api/auth/") => Err(NOT_FOUND),
        _ => records_route(method, request, context).await,
    }
}

const NOT_FOUND: Failure = Failure::code(404, "NOT_FOUND", "Not found");

async fn records_route<D: Database>(
    method: &str,
    request: &Request,
    context: &Context<'_, D>,
) -> Result<Response, Failure> {
    let path = request.path.strip_prefix("/api/").ok_or(NOT_FOUND)?;
    let path: Vec<&str> = path.split('/').collect();
    let who = &Caller::new(request, context)?;
    let answer = match (method, path.as_slice()) {
        ("GET", ["accounts"]) => accounts::list(who).await,
        ("POST", ["accounts"]) => accounts::create(who).await,
        ("GET", ["accounts", id]) => accounts::get(who, id).await,
        ("PUT", ["accounts", id]) => accounts::update(who, id).await,
        ("DELETE", ["accounts", id]) => accounts::remove(who, id).await,
        ("PUT", ["accounts", id, "status"]) => accounts::set_archived(who, id).await,
        ("GET", ["accounts", id, "card"]) => accounts::card_status(who, id).await,
        ("GET", ["categories"]) => categories::list(who).await,
        ("POST", ["categories"]) => categories::create(who).await,
        ("GET", ["categories", id]) => categories::get(who, id).await,
        ("PUT", ["categories", id]) => categories::update(who, id).await,
        ("DELETE", ["categories", id]) => categories::remove(who, id).await,
        ("GET", ["transactions"]) => transactions::list(who).await,
        ("POST", ["transactions"]) => transactions::create(who).await,
        ("GET", ["transactions", "search"]) => transactions::search(who).await,
        ("GET", ["transactions", id]) => transactions::get(who, id).await,
        ("PUT", ["transactions", id]) => transactions::update(who, id).await,
        ("DELETE", ["transactions", id]) => transactions::remove(who, id).await,
        ("GET", ["transfers"]) => transfers::list(who).await,
        ("POST", ["transfers"]) => transfers::create(who).await,
        ("GET", ["transfers", id]) => transfers::get(who, id).await,
        ("PUT", ["transfers", id]) => transfers::update(who, id).await,
        ("DELETE", ["transfers", id]) => transfers::remove(who, id).await,
        _ => Err(NOT_FOUND),
    };
    answer.map(|body| Response::ok(&body))
}

/// Another page could write in the name of whoever is signed in here.
fn check_origin(request: &Request) -> Result<(), Failure> {
    let from = request
        .header("origin")
        .or_else(|| request.header("expo-origin"));
    match from {
        Some(from) if from == request.origin || from == APP => Ok(()),
        Some(_) => Err(Failure::code(403, "INVALID_ORIGIN", "Invalid origin")),
        None if request.header("cookie").is_none() => Ok(()),
        // The app of version 2 does not say it here. Browsers always do, and ask before a DELETE.
        None if !request.path.starts_with("/api/auth/") => Ok(()),
        None => Err(Failure::code(
            403,
            "MISSING_OR_NULL_ORIGIN",
            "Missing or null Origin",
        )),
    }
}
