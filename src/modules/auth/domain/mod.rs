pub mod attempts;
pub mod devices;
pub mod recovery_code;
pub mod session;

use thiserror::Error;

use crate::modules::users::domain::UserError;

/// Where a request comes from.
pub struct Client {
    /// Nothing when nobody can be sure of it.
    pub address: Option<String>,
    /// How its browser or its app calls itself.
    pub agent: String,
    /// What it asks for: each thing has its own attempts.
    pub action: String,
}

impl Client {
    /// Those of all without an address go together: Cloudflare always writes it.
    pub fn key(&self) -> String {
        let address = self.address.as_deref().unwrap_or("no-trusted-ip");
        format!("{address}|{}", self.action)
    }
}

/// In the words of Better Auth, except the ones of the devices: the person reads those.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Invalid username or password")]
    WrongUsernameOrPassword,
    /// A name that nobody can have.
    #[error(transparent)]
    ImpossibleUsername(UserError),
    #[error("Too many attempts for this user")]
    UserLocked,
    /// Seconds to wait.
    #[error("Too many requests")]
    TooMany { wait: i64 },
    /// The same for a user who does not exist and for a wrong code.
    #[error("Invalid user or recovery code")]
    WrongRecoveryCode,
    #[error("Invalid body")]
    ImpossibleRecoveryCode,
    #[error("Para salir de aquí usa «Cerrar sesión».")]
    OwnDevice,
    #[error("Esa sesión ya estaba cerrada.")]
    DeviceNotFound,
}
