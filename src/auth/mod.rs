//! Users and sessions. It reads and writes the same tables as the server of version 2, made with
//! Better Auth, so both work at the same time with the same passwords.

mod account;
mod attempts;
mod common_password;
mod cookie;
pub mod devices;
mod password;
mod random;
mod recovery;
mod session;
mod sign_in;
mod sign_up;
mod user;

pub use account::{change_password, delete_user, update_user};
pub use cookie::read as token_of;
#[cfg(target_arch = "wasm32")]
pub use password::{Derived, derive};
pub use password::{Deriver, Here, hex};
pub use recovery::{new_recovery_code, recover};
pub use session::{session, sign_out};
pub use sign_in::{sign_in_with_email, sign_in_with_username};
pub use sign_up::sign_up;
