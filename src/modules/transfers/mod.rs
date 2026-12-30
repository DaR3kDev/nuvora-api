//! Money that goes from one account to another.

mod application;
mod domain;
mod infrastructure;
pub mod presentation;
#[allow(dead_code)] // They only describe.
pub mod schemas;

pub use infrastructure::{NAMES, search};
