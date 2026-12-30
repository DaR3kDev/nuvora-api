//! How the database is reached: `connection` is what any of them can do, `entities` are the tables, `query` writes what is asked, `transaction` keeps each
//! person with their own records, and `turso` is how that one is asked over HTTP.

#[cfg(target_arch = "wasm32")]
pub mod cloudflare;
mod connection;
pub mod entities;
pub mod query;
pub mod transaction;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub mod turso;

pub use connection::{Database, Error, Row, Statement, Value};
