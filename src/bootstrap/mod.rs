//! Puts the server together. `worker` is where Cloudflare comes in, instead of a `main`.

mod app;
mod middleware;
mod routes;
mod state;
#[cfg(target_arch = "wasm32")]
mod worker;

pub use app::router;
pub use state::Context;
