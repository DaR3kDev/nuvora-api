use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use sha2::Sha256;

use crate::http::{Failure, Request};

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
