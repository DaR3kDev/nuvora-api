use axum::body::{Body, to_bytes};
use axum::extract::FromRequest;
use axum::http::request::Parts;
use percent_encoding::percent_decode_str;
use serde::de::DeserializeOwned;

use crate::shared::Failure;

/// In bytes. The largest request is an import with all its notes full.
pub const MAX_BODY: usize = 128 * 1024;
/// Anybody can send the ones to sign in without a session, and none has more than a few texts.
const MAX_AUTH_BODY: usize = 16 * 1024;

pub struct Request {
    pub method: String,
    /// `https://host`, without a path.
    pub origin: String,
    pub path: String,
    /// As it comes in the address, without the "?".
    pub query: String,
    /// With their names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// All but the body.
    pub fn new(parts: &Parts) -> Self {
        let uri = &parts.uri;
        let headers = parts.headers.iter().filter_map(|(name, value)| {
            let value = std::str::from_utf8(value.as_bytes()).ok()?;
            Some((name.as_str().to_owned(), value.to_owned()))
        });
        Self {
            method: parts.method.to_string(),
            origin: match (uri.scheme_str(), uri.authority()) {
                (Some(scheme), Some(host)) => format!("{scheme}://{host}"),
                _ => String::new(),
            },
            path: uri.path().into(),
            query: uri.query().unwrap_or_default().into(),
            headers: headers.collect(),
            body: vec![],
        }
    }

    pub fn is_auth(&self) -> bool {
        self.path.starts_with("/api/auth/")
    }

    /// What comes in the address with a name, if it says something.
    pub fn asked(&self, name: &str) -> Option<String> {
        let (_, value) = self
            .query
            .split('&')
            .filter_map(|one| one.split_once('='))
            .find(|(key, _)| *key == name)?;
        let value = value.replace('+', " ");
        let value = percent_decode_str(&value).decode_utf8_lossy();
        (!value.is_empty()).then(|| value.into_owned())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn is_secure(&self) -> bool {
        self.origin.starts_with("https://")
    }

    /// Requiring JSON makes browsers ask first before writing from another site.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        if !self
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("application/json"))
        {
            return Err(Failure::code(
                415,
                "UNSUPPORTED_MEDIA_TYPE",
                "JSON expected",
            ));
        }
        serde_json::from_slice(&self.body)
            .map_err(|_| Failure::code(400, "VALIDATION_ERROR", "Invalid body"))
    }

    /// The address it comes from, which Cloudflare writes and nobody else can.
    /// A home has a whole range of the long ones, so they count as one.
    pub fn address(&self) -> Option<String> {
        match self.header("cf-connecting-ip")?.parse().ok()? {
            std::net::IpAddr::V4(address) => Some(address.to_string()),
            std::net::IpAddr::V6(address) => match address.to_ipv4_mapped() {
                Some(short) => Some(short.to_string()),
                None => {
                    let [a, b, c, d, ..] = address.segments();
                    Some(std::net::Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).to_string())
                }
            },
        }
    }
}

/// It counts while it reads: a sender can leave out the length, or lie about it.
impl<S: Send + Sync> FromRequest<S> for Request {
    type Rejection = Failure;

    async fn from_request(request: axum::extract::Request, _: &S) -> Result<Self, Failure> {
        let (parts, body): (Parts, Body) = request.into_parts();
        let mut request = Self::new(&parts);
        let (max, too_large) = if request.is_auth() {
            let error = Failure::code(413, "PAYLOAD_TOO_LARGE", "Too large");
            (MAX_AUTH_BODY, error)
        } else {
            let error = Failure::said(413, "Eso es demasiado grande para guardarlo.");
            (MAX_BODY, error)
        };
        request.body = to_bytes(body, max).await.map_err(|_| too_large)?.into();
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(query: &str, address: &str) -> Request {
        Request {
            method: "GET".into(),
            origin: "https://nuvora.test".into(),
            path: "/".into(),
            query: query.into(),
            headers: vec![("cf-connecting-ip".into(), address.into())],
            body: vec![],
        }
    }

    #[test]
    fn an_address_is_written_in_one_way() {
        for (address, expected) in [
            ("203.0.113.7", Some("203.0.113.7")),
            // The same one, written as a long one.
            ("::ffff:203.0.113.7", Some("203.0.113.7")),
            ("2001:db8:1:2:3:4:5:6", Some("2001:db8:1:2::")),
            ("2001:DB8:1:2::9", Some("2001:db8:1:2::")),
            ("203.0.113.7, 198.51.100.1", None),
            ("", None),
        ] {
            assert_eq!(request("", address).address().as_deref(), expected);
        }
    }

    #[test]
    fn what_is_asked_comes_as_it_was_typed() {
        let request = request("q=caf%C3%A9+con%26pan&empty=&alone&q=otro", "");
        assert_eq!(request.asked("q").as_deref(), Some("café con&pan"));
        for name in ["empty", "alone", "other"] {
            assert_eq!(request.asked(name), None, "{name}");
        }
    }
}
