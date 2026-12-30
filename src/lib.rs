//! The server of Nuvora. Everything here works the same on Cloudflare and on a computer: only
//! `worker` knows where it runs.

mod auth;
pub mod db;
pub mod http;
mod router;
mod time;
pub mod turso;
#[cfg(target_arch = "wasm32")]
mod worker;

use db::Database;
use http::{Request, Response};

/// What a request needs besides what it says.
pub struct Context<'a, D> {
    pub db: &'a D,
    /// Signs the sessions. With another one, everybody has to sign in again.
    pub secret: &'a str,
    /// Milliseconds since 1970.
    pub now: i64,
}

pub async fn handle<D: Database>(request: &Request, context: &Context<'_, D>) -> Response {
    router::answer(request, context).await
}
