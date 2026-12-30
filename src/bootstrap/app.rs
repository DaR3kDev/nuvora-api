//! The whole server, with Axum.

use axum::Router;
use axum::extract::State;
use axum::middleware::{from_fn_with_state, map_response};

use super::state::{Context, Shared};
use super::{middleware, routes};
use crate::infrastructure::database::Database;
use crate::shared::types::caller::Caller;
use crate::shared::{Failure, Request};

const NOT_FOUND: Failure = Failure::code(404, "NOT_FOUND", "Not found");

/// Without a session, nothing tells which addresses exist.
async fn not_found<D: Database + 'static>(
    State(context): State<Shared<D>>,
    request: Request,
) -> Failure {
    if request.is_auth() || !request.path.starts_with("/api/") {
        return NOT_FOUND;
    }
    Caller::new(&request, &*context).err().unwrap_or(NOT_FOUND)
}

/// For one request.
pub fn router<D: Database + 'static>(context: Context<D>) -> Router {
    let cors = (!context.web.is_empty()).then(|| middleware::cors(&context.web));
    let context = Shared::new(context);
    let mut router = routes::all::<D>()
        .fallback(not_found::<D>)
        .method_not_allowed_fallback(not_found::<D>)
        .layer(from_fn_with_state(context.clone(), middleware::check::<D>));
    if let Some(cors) = cors {
        router = router.layer(cors);
    }
    router
        .layer(map_response(middleware::protect))
        .with_state(context)
}
