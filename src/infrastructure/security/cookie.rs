//! The session travels in a signed cookie, the same one as in version 2.

use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use sha2::Sha256;

use crate::shared::{Failure, Request};

const NAME: &str = "better-auth.session_token";
/// Like `encodeURIComponent`.
const KEPT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// With this beginning, browsers only keep it if it came over a secure connection.
fn name(request: &Request) -> String {
    format!(
        "{}{NAME}",
        if request.is_secure() { "__Secure-" } else { "" }
    )
}

fn signer(secret: &str) -> Result<Hmac<Sha256>, Failure> {
    Hmac::new_from_slice(secret.as_bytes()).map_err(|_| Failure::Broken("Wrong secret".into()))
}

/// The key of the session, if this server signed it. Without asking the database for any other.
pub fn read(request: &Request, secret: &str) -> Result<Option<String>, Failure> {
    let name = name(request);
    let cookies = request.header("cookie").unwrap_or_default();
    let Some(value) = cookies
        .split(';')
        .filter_map(|one| one.trim().split_once('='))
        .find(|(key, _)| *key == name)
    else {
        return Ok(None);
    };
    // Browsers send it as it was written, and the old app without its percentages.
    let Ok(value) = percent_decode_str(value.1).decode_utf8() else {
        return Ok(None);
    };
    let Some((token, signature)) = value.rsplit_once('.') else {
        return Ok(None);
    };
    let Ok(signature) = STANDARD.decode(signature) else {
        return Ok(None);
    };
    let is_ours = signer(secret)?
        .chain_update(token)
        .verify_slice(&signature)
        .is_ok();
    Ok(is_ours.then(|| token.into()))
}

pub fn write(
    request: &Request,
    secret: &str,
    token: &str,
    seconds: i64,
) -> Result<String, Failure> {
    let signature = STANDARD.encode(signer(secret)?.chain_update(token).finalize().into_bytes());
    let value = format!("{token}.{signature}");
    Ok(cookie(
        request,
        &utf8_percent_encode(&value, KEPT).to_string(),
        seconds,
    ))
}

pub fn erase(request: &Request) -> String {
    cookie(request, "", 0)
}

fn cookie(request: &Request, value: &str, seconds: i64) -> String {
    let secure = if request.is_secure() { "; Secure" } else { "" };
    format!(
        "{}={value}; Max-Age={seconds}; Path=/; HttpOnly{secure}; SameSite=Lax",
        name(request)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(origin: &str, cookie: &str) -> Request {
        Request {
            method: "GET".into(),
            origin: origin.into(),
            path: "/".into(),
            query: String::new(),
            headers: vec![("cookie".into(), cookie.into())],
            body: vec![],
        }
    }

    const SAFE: &str = "https://nuvora.test";
    const LOCAL: &str = "http://127.0.0.1:8787";

    /// What the browser keeps, and the rest of what it was told.
    fn written(origin: &str) -> (String, String) {
        let cookie = write(&request(origin, ""), "secreto", "token", 60).unwrap();
        let (kept, rest) = cookie.split_once("; ").unwrap();
        (kept.into(), rest.into())
    }

    #[test]
    fn only_a_secure_connection_has_a_secure_cookie() {
        let (safe, rest) = written(SAFE);
        assert!(safe.starts_with("__Secure-better-auth.session_token=token."));
        assert_eq!(rest, "Max-Age=60; Path=/; HttpOnly; Secure; SameSite=Lax");
        let (local, rest) = written(LOCAL);
        assert!(local.starts_with("better-auth.session_token=token."));
        assert_eq!(rest, "Max-Age=60; Path=/; HttpOnly; SameSite=Lax");

        let token = |origin, cookie: &str| read(&request(origin, cookie), "secreto").unwrap();
        assert_eq!(token(SAFE, &safe).as_deref(), Some("token"));
        assert_eq!(token(LOCAL, &local).as_deref(), Some("token"));
        assert_eq!(token(SAFE, &local), None);
        assert_eq!(token(LOCAL, &safe), None);
    }

    #[test]
    fn the_old_app_sends_it_without_percentages() {
        let (cookie, _) = written(SAFE);
        assert!(cookie.ends_with("%3D"), "{cookie}");
        let plain = percent_decode_str(&cookie).decode_utf8().unwrap();
        let token = read(&request(SAFE, &plain), "secreto").unwrap();
        assert_eq!(token.as_deref(), Some("token"));
    }

    #[test]
    fn another_secret_did_not_sign_it() {
        let (cookie, _) = written(SAFE);
        assert_eq!(read(&request(SAFE, &cookie), "otro").unwrap(), None);
        assert_eq!(read(&request(SAFE, ""), "secreto").unwrap(), None);
    }
}
