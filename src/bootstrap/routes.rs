//! Every address of the server.

use std::pin::Pin;

use axum::Router;
use axum::extract::{Path, State};
use axum::routing::{delete, get, post, put};
use send_wrapper::SendWrapper;

use super::state::{Context, Shared};
use crate::documentation::openapi;
use crate::infrastructure::database::Database;
use crate::modules::accounts::presentation as accounts;
use crate::modules::auth::presentation as auth;
use crate::modules::budgets::presentation as budgets;
use crate::modules::categories::presentation as categories;
use crate::modules::debts::presentation as debts;
use crate::modules::pockets::presentation as pockets;
use crate::modules::recurring_transactions::presentation as recurring;
use crate::modules::reports::presentation as reports;
use crate::modules::salary_plan::presentation as salary_plan;
use crate::modules::streak::presentation as streak;
use crate::modules::transactions::presentation as transactions;
use crate::modules::transfers::presentation as transfers;
use crate::modules::users::presentation as users;
use crate::shared::types::caller::{Answer, Caller};
use crate::shared::{Failure, Request, Response};

type Pair = Path<(String, String)>;
type Reply = SendWrapper<Pin<Box<dyn Future<Output = Result<Response, Failure>>>>>;

fn reply(work: impl Future<Output = Result<Response, Failure>> + 'static) -> Reply {
    SendWrapper::new(Box::pin(work))
}

/// A route of what somebody recorded.
fn on<D: Database + 'static>(
    work: impl AsyncFn(&Caller<'_, D>) -> Answer + Copy + Send + Sync + 'static,
) -> impl Fn(State<Shared<D>>, Request) -> Reply + Clone + Send + Sync + 'static {
    move |State(context), request| {
        reply(async move {
            Ok(Response::ok(
                &work(&Caller::new(&request, &context)?).await?,
            ))
        })
    }
}

/// With the id of the address.
fn on_one<D: Database + 'static>(
    work: impl AsyncFn(&Caller<'_, D>, &str) -> Answer + Copy + Send + Sync + 'static,
) -> impl Fn(State<Shared<D>>, Path<String>, Request) -> Reply + Clone + Send + Sync + 'static {
    move |State(context), Path(id), request| {
        reply(async move {
            Ok(Response::ok(
                &work(&Caller::new(&request, &context)?, &id).await?,
            ))
        })
    }
}

fn on_two<D: Database + 'static>(
    work: impl AsyncFn(&Caller<'_, D>, &str, &str) -> Answer + Copy + Send + Sync + 'static,
) -> impl Fn(State<Shared<D>>, Pair, Request) -> Reply + Clone + Send + Sync + 'static {
    move |State(context), Path((id, other)), request| {
        reply(async move {
            Ok(Response::ok(
                &work(&Caller::new(&request, &context)?, &id, &other).await?,
            ))
        })
    }
}

/// A route of the user and their sessions, which writes its whole answer.
fn auth_on<D: Database + 'static>(
    work: impl AsyncFn(&Request, &Context<D>) -> Result<Response, Failure>
    + Copy
    + Send
    + Sync
    + 'static,
) -> impl Fn(State<Shared<D>>, Request) -> Reply + Clone + Send + Sync + 'static {
    move |State(context), request| reply(async move { work(&request, &context).await })
}

fn auth_on_one<D: Database + 'static>(
    work: impl AsyncFn(&Request, &Context<D>, &str) -> Result<Response, Failure>
    + Copy
    + Send
    + Sync
    + 'static,
) -> impl Fn(State<Shared<D>>, Path<String>, Request) -> Reply + Clone + Send + Sync + 'static {
    move |State(context), Path(id), request| {
        reply(async move { work(&request, &context, &id).await })
    }
}

/// All but what to do with the rest of the addresses.
pub fn all<D: Database + 'static>() -> Router<Shared<D>> {
    Router::new()
        .route("/api/docs", get(async || openapi::page()))
        .route("/api/openapi.json", get(async || openapi::description()))
        .route("/api/auth/ok", get(auth::is_up))
        .route("/api/auth/get-session", get(auth_on(auth::session)))
        .route(
            "/api/auth/sign-in/username",
            post(auth_on(auth::sign_in_with_username)),
        )
        .route("/api/auth/sign-in/recovery", post(auth_on(auth::recover)))
        .route("/api/auth/sign-up/email", post(auth_on(auth::sign_up)))
        .route("/api/auth/sign-out", post(auth_on(auth::sign_out)))
        .route(
            "/api/auth/recovery-code",
            post(auth_on(auth::new_recovery_code)),
        )
        .route("/api/auth/update-user", post(auth_on(users::update)))
        .route(
            "/api/auth/change-password",
            post(auth_on(users::change_password)),
        )
        .route("/api/auth/delete-user", post(auth_on(users::delete)))
        .route(
            "/api/devices",
            get(auth_on(auth::devices)).delete(auth_on(auth::close_other_devices)),
        )
        .route("/api/devices/{id}", delete(auth_on_one(auth::close_device)))
        .route(
            "/api/accounts",
            get(on(accounts::list)).post(on(accounts::create)),
        )
        .route(
            "/api/accounts/{id}",
            get(on_one(accounts::get))
                .put(on_one(accounts::update))
                .delete(on_one(accounts::remove)),
        )
        .route(
            "/api/accounts/{id}/status",
            put(on_one(accounts::set_archived)),
        )
        .route(
            "/api/accounts/{id}/card",
            get(on_one(accounts::card_status)),
        )
        .route(
            "/api/categories",
            get(on(categories::list)).post(on(categories::create)),
        )
        .route(
            "/api/categories/{id}",
            get(on_one(categories::get))
                .put(on_one(categories::update))
                .delete(on_one(categories::remove)),
        )
        .route(
            "/api/transactions",
            get(on(transactions::list)).post(on(transactions::create)),
        )
        .route(
            "/api/transactions/{id}",
            get(on_one(transactions::get))
                .put(on_one(transactions::update))
                .delete(on_one(transactions::remove)),
        )
        .route("/api/transactions/search", get(on(transactions::search)))
        .route("/api/import", post(on(transactions::import)))
        .route("/api/import/undo", post(on(transactions::undo_import)))
        .route(
            "/api/transfers",
            get(on(transfers::list)).post(on(transfers::create)),
        )
        .route(
            "/api/transfers/{id}",
            get(on_one(transfers::get))
                .put(on_one(transfers::update))
                .delete(on_one(transfers::remove)),
        )
        .route(
            "/api/recurring",
            get(on(recurring::list)).post(on(recurring::create)),
        )
        .route(
            "/api/recurring/{id}",
            get(on_one(recurring::get))
                .put(on_one(recurring::update))
                .delete(on_one(recurring::remove)),
        )
        .route("/api/pocket-schedule", post(on(recurring::run)))
        .route(
            "/api/pockets",
            get(on(pockets::list)).post(on(pockets::create)),
        )
        .route(
            "/api/pockets/{id}",
            get(on_one(pockets::get))
                .put(on_one(pockets::update))
                .delete(on_one(pockets::remove)),
        )
        .route("/api/pockets/{id}/status", put(on_one(pockets::set_status)))
        .route(
            "/api/pockets/{id}/movements",
            get(on_one(pockets::movements)),
        )
        .route("/api/pocket-movements", post(on(pockets::move_money)))
        .route("/api/debts", get(on(debts::list)).post(on(debts::create)))
        .route(
            "/api/debts/{id}",
            put(on_one(debts::update)).delete(on_one(debts::remove)),
        )
        .route("/api/debts/{id}/payments", post(on_one(debts::add_payment)))
        .route(
            "/api/debts/{id}/payments/{payment}",
            put(on_two(debts::update_payment)).delete(on_two(debts::remove_payment)),
        )
        .route("/api/budgets", get(on(budgets::list)))
        .route(
            "/api/budgets/{id}",
            put(on_one(budgets::save)).delete(on_one(budgets::remove)),
        )
        .route(
            "/api/salary-plan",
            get(on(salary_plan::get))
                .put(on(salary_plan::save))
                .delete(on(salary_plan::remove)),
        )
        .route(
            "/api/streak",
            get(on(streak::get)).post(on(streak::mark_quiet)),
        )
        .route("/api/summary", get(on(reports::summary)))
        .route("/api/history", get(on(reports::history)))
        .route("/api/export", get(on(reports::export)))
}
