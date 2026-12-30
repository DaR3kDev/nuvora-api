//! The server of Nuvora. Only what is under `cfg(target_arch = "wasm32")` knows that it runs on
//! Cloudflare: the rest works the same on a computer. See `docs/architecture.md`.

mod bootstrap;
mod config;
mod documentation;
mod infrastructure;
mod modules;
mod shared;

pub use bootstrap::{Context, router};
pub use config::settings::{Settings, SettingsError};
pub use infrastructure::database;
pub use infrastructure::security::cipher::Cipher;
pub use infrastructure::security::limiter::Limiter;
pub use infrastructure::security::password::{Deriver, Here, Recipe};
pub use shared::types::request::MAX_BODY;
