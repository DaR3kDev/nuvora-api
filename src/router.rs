use serde_json::json;

use crate::Context;
use crate::auth::{self, devices};
use crate::caller::Caller;
use crate::db::Database;
use crate::http::{Failure, Request, Response};
use crate::records::{
    accounts, budgets, categories, debts, import, pockets, recurring, salary_plan, streak,
    transactions, transfers,
};
use crate::reports::{export, history, salary_month, summary};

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
        ("GET", ["pockets"]) => pockets::list(who).await,
        ("POST", ["pockets"]) => pockets::create(who).await,
        ("GET", ["pockets", id]) => pockets::get(who, id).await,
        ("PUT", ["pockets", id]) => pockets::update(who, id).await,
        ("DELETE", ["pockets", id]) => pockets::remove(who, id).await,
        ("PUT", ["pockets", id, "status"]) => pockets::set_status(who, id).await,
        ("GET", ["pockets", id, "movements"]) => pockets::movements(who, id).await,
        ("POST", ["pocket-movements"]) => pockets::move_money(who).await,
        ("POST", ["pocket-schedule"]) => recurring::run(who).await,
        ("GET", ["debts"]) => debts::list(who).await,
        ("POST", ["debts"]) => debts::create(who).await,
        ("PUT", ["debts", id]) => debts::update(who, id).await,
        ("DELETE", ["debts", id]) => debts::remove(who, id).await,
        ("POST", ["debts", id, "payments"]) => debts::add_payment(who, id).await,
        ("PUT", ["debts", id, "payments", payment]) => {
            debts::update_payment(who, id, payment).await
        }
        ("DELETE", ["debts", id, "payments", payment]) => {
            debts::remove_payment(who, id, payment).await
        }
        ("GET", ["recurring"]) => recurring::list(who).await,
        ("POST", ["recurring"]) => recurring::create(who).await,
        ("GET", ["recurring", id]) => recurring::get(who, id).await,
        ("PUT", ["recurring", id]) => recurring::update(who, id).await,
        ("DELETE", ["recurring", id]) => recurring::remove(who, id).await,
        ("GET", ["budgets"]) => budgets::list(who).await,
        ("PUT", ["budgets", id]) => budgets::save(who, id).await,
        ("DELETE", ["budgets", id]) => budgets::remove(who, id).await,
        ("GET", ["salary-plan"]) => salary_month::get(who).await,
        ("PUT", ["salary-plan"]) => salary_plan::save(who).await,
        ("DELETE", ["salary-plan"]) => salary_plan::remove(who).await,
        ("GET", ["streak"]) => streak::get(who).await,
        ("POST", ["streak"]) => streak::mark_quiet(who).await,
        ("GET", ["summary"]) => summary::get(who).await,
        ("GET", ["history"]) => history::get(who).await,
        ("GET", ["export"]) => export::get(who).await,
        ("POST", ["import"]) => import::add(who).await,
        ("POST", ["import", "undo"]) => import::undo(who).await,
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
