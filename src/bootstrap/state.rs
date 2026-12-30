use std::ops::Deref;
use std::rc::Rc;

use send_wrapper::SendWrapper;

use crate::infrastructure::security::cipher::Cipher;
use crate::infrastructure::security::limiter::Limiter;
use crate::infrastructure::security::password::Deriver;

/// What a request needs besides what it says.
pub struct Context<D> {
    pub db: D,
    pub deriver: Rc<dyn Deriver>,
    /// Opens the personal data. With another key, nobody can read what is already saved.
    pub cipher: Cipher,
    pub limiter: Rc<dyn Limiter>,
    /// Signs the sessions. With another one, everybody has to sign in again.
    pub secret: String,
    /// The pages of other addresses that can use it, as `https://host`.
    pub web: Vec<String>,
    /// Milliseconds since 1970.
    pub now: i64,
}

/// Axum is made for servers with many threads. Here each request stays in one, as Cloudflare runs
/// it, and `SendWrapper` stops whoever tries to take it to another.
pub struct Shared<D>(SendWrapper<Rc<Context<D>>>);

impl<D> Shared<D> {
    pub fn new(context: Context<D>) -> Self {
        Self(SendWrapper::new(Rc::new(context)))
    }
}

impl<D> Clone for Shared<D> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<D> Deref for Shared<D> {
    type Target = Context<D>;

    fn deref(&self) -> &Context<D> {
        &self.0
    }
}
