//! Where Cloudflare comes in.

use std::rc::Rc;

use axum::response::IntoResponse;
use tower::ServiceExt;
use worker::{Date, Env, HttpRequest, event};

use super::{Context, router};
use crate::config::environment;
use crate::infrastructure::database::{cloudflare::Turso, turso};
use crate::infrastructure::observability;
use crate::infrastructure::security::{cipher::Cipher, limiter::Requests, password_object::Apart};
use crate::shared::Failure;

fn context(env: &Env) -> Result<Context<Turso>, Failure> {
    let broken = |error: worker::Error| Failure::Broken(error.to_string());
    let settings = environment::read(env).map_err(|error| Failure::Broken(error.to_string()))?;
    Ok(Context {
        db: Turso {
            endpoint: turso::endpoint(&settings.database_url),
            token: settings.database_token,
        },
        deriver: Rc::new(Apart(env.durable_object("PASSWORDS").map_err(broken)?)),
        cipher: Cipher::new(&settings.data_key)?,
        limiter: Rc::new(Requests(env.rate_limiter("REQUESTS").ok())),
        secret: settings.secret,
        web: settings.web,
        now: Date::now().as_millis() as i64,
    })
}

#[event(start)]
fn start() {
    observability::tracing::start();
}

#[event(fetch)]
async fn fetch(
    request: HttpRequest,
    env: Env,
    _: worker::Context,
) -> worker::Result<axum::response::Response> {
    match context(&env) {
        Ok(context) => Ok(router(context).oneshot(request).await?),
        // Such as a missing key. Without this, Cloudflare answers a page that the app cannot read.
        Err(failure) => Ok(failure.into_response()),
    }
}
