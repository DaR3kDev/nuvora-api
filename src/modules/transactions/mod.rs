//! Money that comes in or goes out.

mod application;
pub mod domain;
mod infrastructure;
pub mod presentation;
#[allow(dead_code)] // They only describe.
pub mod schemas;
pub mod search;

pub use application::check;
pub use infrastructure::{narrow, select_category};
