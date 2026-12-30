//! What changes from one place to another. It is checked as a whole, so a wrong one is known at once
//! and by its name.

use thiserror::Error;

/// A shorter one could be guessed, and with it anybody could sign sessions.
const SHORTEST_SECRET: usize = 32;

/// The errors say which one is wrong, never what it has.
#[derive(Debug, Error, PartialEq)]
pub enum SettingsError {
    #[error("{0} is missing")]
    Missing(&'static str),
    #[error("AUTH_SECRET has to have at least {SHORTEST_SECRET} characters")]
    WeakSecret,
    #[error("TURSO_DATABASE_URL has to start with libsql:// or https://")]
    UnsafeDatabase,
    #[error("each one of WEB_ORIGINS has to be like https://app.nuvora.co, without a path")]
    WrongOrigin,
}

#[derive(Debug)]
pub struct Settings {
    pub database_url: String,
    /// Empty only in a database of this computer.
    pub database_token: String,
    /// Signs the sessions.
    pub secret: String,
    /// The pages of other addresses that can use the server.
    pub web: Vec<String>,
}

/// `http://127.0.0.1:8126`: what does not leave this computer needs no protection.
fn is_local(address: &str) -> bool {
    address.strip_prefix("http://").is_some_and(|rest| {
        let host = rest.split([':', '/']).next().unwrap_or_default();
        matches!(host, "127.0.0.1" | "localhost")
    })
}

fn is_origin(address: &str) -> bool {
    let host = address.strip_prefix("https://").or_else(|| {
        address
            .strip_prefix("http://")
            .filter(|_| is_local(address))
    });
    host.is_some_and(|host| {
        !host.is_empty()
            && host.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-:".contains(&byte)
            })
    })
}

impl Settings {
    /// `get` gives each one by its name.
    pub fn read(get: impl Fn(&str) -> Option<String>) -> Result<Self, SettingsError> {
        let find = |name| {
            get(name)
                .filter(|value| !value.trim().is_empty())
                .ok_or(SettingsError::Missing(name))
        };
        let database_url = find("TURSO_DATABASE_URL")?;
        let is_local = is_local(&database_url);
        let is_safe = ["libsql://", "https://"]
            .iter()
            .any(|start| database_url.starts_with(start));
        if !is_local && !is_safe {
            return Err(SettingsError::UnsafeDatabase);
        }
        let database_token = match find("TURSO_AUTH_TOKEN") {
            Err(_) if is_local => String::new(),
            token => token?,
        };
        let web: Vec<String> = get("WEB_ORIGINS")
            .unwrap_or_default()
            .split_whitespace()
            .map(Into::into)
            .collect();
        if !web.iter().all(|one| is_origin(one)) {
            return Err(SettingsError::WrongOrigin);
        }
        let secret = find("AUTH_SECRET")?;
        if secret.trim().len() < SHORTEST_SECRET {
            return Err(SettingsError::WeakSecret);
        }
        Ok(Self {
            database_url,
            database_token,
            secret,
            web,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(url: &str, token: &str, secret: &str, web: &str) -> Result<Settings, SettingsError> {
        Settings::read(|name| {
            let value = match name {
                "TURSO_DATABASE_URL" => url,
                "TURSO_AUTH_TOKEN" => token,
                "AUTH_SECRET" => secret,
                "WEB_ORIGINS" => web,
                _ => return None,
            };
            Some(value.into())
        })
    }

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_wrong_one_is_known_by_its_name() {
        let turso = "libsql://nuvora.turso.io";
        let web = "https://app.nuvora.co http://localhost:8081";
        assert_eq!(read(turso, "t", SECRET, web).unwrap().web.len(), 2);
        assert!(read("http://127.0.0.1:8126", "", SECRET, "").is_ok());
        for (settings, error) in [
            (
                read("", "t", SECRET, ""),
                SettingsError::Missing("TURSO_DATABASE_URL"),
            ),
            (
                read(turso, "", SECRET, ""),
                SettingsError::Missing("TURSO_AUTH_TOKEN"),
            ),
            (
                read(turso, "t", " ", ""),
                SettingsError::Missing("AUTH_SECRET"),
            ),
            (
                read(turso, "t", &SECRET[1..], ""),
                SettingsError::WeakSecret,
            ),
            (
                read("http://nuvora.turso.io", "t", SECRET, ""),
                SettingsError::UnsafeDatabase,
            ),
            (
                read("http://localhost.otro.com", "t", SECRET, ""),
                SettingsError::UnsafeDatabase,
            ),
        ] {
            assert_eq!(settings.unwrap_err(), error);
        }
        for wrong in [
            "*",
            "https://",
            "http://app.nuvora.co",
            "https://app.nuvora.co/",
            "https://*.co",
        ] {
            assert_eq!(
                read(turso, "t", SECRET, wrong).unwrap_err(),
                SettingsError::WrongOrigin,
                "{wrong}"
            );
        }
    }
}
