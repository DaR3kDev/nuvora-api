//! The slow part of the passwords, in a Durable Object: it has more time than a request. It keeps
//! nothing, and only this server can reach it.

use worker::{
    DurableObject, Env, Method, ObjectNamespace, Request, RequestInit, Response, Result, State,
    durable_object, wasm_bindgen,
};

use super::password::{Derived, Deriver, Recipe, derive};
use crate::shared::Failure;

/// Each object does one at a time, so they are shared among several.
const OBJECTS: u8 = 8;

#[durable_object]
pub struct Passwords;

impl DurableObject for Passwords {
    fn new(_: State, _: Env) -> Self {
        Self
    }

    async fn fetch(&self, mut request: Request) -> Result<Response> {
        let (recipe, password, salt): (Recipe, String, String) = request.json().await?;
        match derive(recipe, &password, &salt) {
            Ok(key) => Response::ok(key),
            Err(_) => Response::error("the password failed", 500),
        }
    }
}

/// Asks one of the objects.
pub struct Apart(pub ObjectNamespace);

impl Apart {
    async fn ask(&self, name: &str, body: &str) -> Result<String> {
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_body(Some(wasm_bindgen::JsValue::from_str(body)));
        let request = Request::new_with_init("https://passwords/", &init)?;
        let stub = self.0.id_from_name(name)?.get_stub()?;
        let mut answer = stub.fetch_with_request(request).await?;
        match answer.status_code() {
            200 => answer.text().await,
            status => Err(format!("it answered {status}").into()),
        }
    }
}

impl Deriver for Apart {
    fn derive<'a>(&'a self, recipe: Recipe, password: &'a str, salt: &'a str) -> Derived<'a> {
        Box::pin(async move {
            let body = serde_json::json!([recipe, password, salt]).to_string();
            let place = salt.bytes().fold(0, u8::wrapping_add) % OBJECTS;
            // It gives the same every time, so asking another one again is safe.
            for name in [place, (place + 1) % OBJECTS] {
                match self.ask(&name.to_string(), &body).await {
                    Ok(key) => return Ok(key),
                    Err(error) => tracing::warn!(%error, "A password could not be checked"),
                }
            }
            Err(Failure::Broken("No password object answered".into()))
        })
    }
}
