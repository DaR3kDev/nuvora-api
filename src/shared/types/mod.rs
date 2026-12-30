//! The values that all the modules speak with. The days, the months and the money are the same as in
//! the `rust/rules` of the app: `tests/fixtures/rules.json` has the cases that both are checked with.

pub mod caller;
pub mod day;
pub mod fields;
pub mod money;
pub mod month;
pub mod percent;
pub mod request;
#[allow(dead_code)] // They only describe.
pub mod schema;
