//! The whole server, asked as the app does, with the real tables in memory.

#[path = "../common/mod.rs"]
mod common;

mod auth;
mod balances;
mod debts;
mod docs;
mod isolation;
mod layers;
mod limits;
mod migrations;
mod personal_data;
mod plans;
mod pockets;
mod queries;
mod records;
mod recurring;
mod reports;
mod security;
mod together;
