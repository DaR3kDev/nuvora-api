use super::Client;
use crate::modules::Done;
use crate::shared::utils::random;

const DAY: i64 = 24 * 60 * 60_000;
/// Without being used. Each day of use starts it again.
pub const LASTS: i64 = 7 * DAY;
/// Of what the device says that it is. The real ones are shorter, and anybody can write another.
const LONGEST_AGENT: usize = 512;

pub struct Session {
    pub id: String,
    pub token: String,
    pub user_id: String,
    pub expires_at: i64,
    pub address: String,
    pub user_agent: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Session {
    pub fn new(client: &Client, user_id: &str, now: i64) -> Done<Self> {
        Ok(Self {
            id: random::id()?,
            token: random::id()?,
            user_id: user_id.into(),
            expires_at: now + LASTS,
            address: client.address.clone().unwrap_or_default(),
            user_agent: client.agent.chars().take(LONGEST_AGENT).collect(),
            created_at: now,
            updated_at: now,
        })
    }

    /// Returns whether there is something to save: once a day, not each time.
    pub fn renew(&mut self, now: i64) -> bool {
        let is_old = self.expires_at - LASTS + DAY <= now;
        if is_old {
            self.expires_at = now + LASTS;
            self.updated_at = now;
        }
        is_old
    }
}
