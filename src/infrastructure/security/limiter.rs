use std::pin::Pin;

/// Counts the requests of each one.
pub trait Limiter {
    /// Whether `sender` can go on.
    fn allows(&self, sender: String) -> Pin<Box<dyn Future<Output = bool> + '_>>;
}

#[cfg(target_arch = "wasm32")]
pub use cloudflare::Requests;

#[cfg(target_arch = "wasm32")]
mod cloudflare {
    use std::pin::Pin;

    use worker::RateLimiter;

    use super::Limiter;

    /// Cloudflare counts them, without asking the database.
    pub struct Requests(pub Option<RateLimiter>);

    impl Limiter for Requests {
        fn allows(&self, sender: String) -> Pin<Box<dyn Future<Output = bool> + '_>> {
            Box::pin(async move {
                let answer = match &self.0 {
                    Some(limiter) => limiter.limit(sender).await.map(|outcome| outcome.success),
                    None => Err("there is no limiter".into()),
                };
                // The limits of attempts to guess a password are still there, so nobody is left out.
                answer.unwrap_or_else(|error| {
                    tracing::warn!(%error, "The requests could not be counted");
                    true
                })
            })
        }
    }
}
