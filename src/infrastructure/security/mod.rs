//! Sessions, passwords and limits, without knowing who asks or for what.

pub mod cookie;
pub mod limiter;
pub mod password;
#[cfg(target_arch = "wasm32")]
pub mod password_object;
