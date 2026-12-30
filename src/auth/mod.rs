//! Users and sessions. It reads and writes the same tables as the server of version 2, made with
//! Better Auth, so both work at the same time with the same passwords.

mod attempts;
mod common_password;
mod cookie;
mod password;
mod random;
mod session;
mod sign_in;
mod sign_up;
mod user;

pub use session::{session, sign_out};
pub use sign_in::{sign_in_with_email, sign_in_with_username};
pub use sign_up::sign_up;
