//! Sessions. It reads and writes the same tables as the server of version 2, made with Better Auth,
//! so the sessions and passwords from there still work here.

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod presentation;
#[allow(dead_code)] // They only describe.
pub mod schemas;

use crate::infrastructure::security::cipher::Cipher;
use crate::infrastructure::security::password::Deriver;
use domain::Client;

/// What it takes to let somebody in: there is no session yet to look for their records.
pub struct Door<'a, D> {
    pub db: &'a D,
    pub deriver: &'a dyn Deriver,
    pub cipher: &'a Cipher,
    pub client: Client,
    pub now: i64,
}
