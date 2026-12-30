//! Where Cloudflare keeps the settings: the secrets, and the public ones in `wrangler.toml`.

use worker::Env;

use super::settings::{Settings, SettingsError};

pub fn read(env: &Env) -> Result<Settings, SettingsError> {
    Settings::read(|name| {
        let secret = env.secret(name).map(|value| value.to_string());
        secret
            .or_else(|_| env.var(name).map(|value| value.to_string()))
            .ok()
    })
}
