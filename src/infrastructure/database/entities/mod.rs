//! The tables of `migrations/`, as SeaORM knows them. They only describe: a change to a table goes in
//! a migration, and here.

pub mod accounts;
pub mod categories;
pub mod credentials;
pub mod debt_payments;
pub mod debts;
pub mod pocket_movements;
pub mod pockets;
pub mod quiet_days;
pub mod rate_limits;
pub mod recovery_codes;
pub mod recurring_transactions;
pub mod salary_parts;
pub mod salary_plans;
pub mod sessions;
pub mod transactions;
pub mod transfers;
pub mod users;
