use futures_util::StreamExt;
use worker::{Date, Env, Fetch, Headers, Method, RequestInit, event, wasm_bindgen::JsValue};

use crate::db::{Database, Error, Row, Statement};
use crate::http::{Failure, Request, Response};
use crate::{Context, handle, turso};

/// In bytes. The largest request, a whole salary plan, takes far less.
const MAX_BODY: usize = 64 * 1024;

struct Turso {
    endpoint: String,
    token: String,
}

impl Turso {
    async fn ask(&self, body: String) -> worker::Result<(u16, String)> {
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        if !self.token.is_empty() {
            headers.set("authorization", &format!("Bearer {}", self.token))?;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_body(Some(JsValue::from_str(&body)));
        let mut answer = Fetch::Request(worker::Request::new_with_init(&self.endpoint, &init)?)
            .send()
            .await?;
        Ok((answer.status_code(), answer.text().await?))
    }
}

impl Database for Turso {
    async fn run(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>, Error> {
        let (status, text) = self
            .ask(turso::question(&statements).to_string())
            .await
            .map_err(|_| Error("Turso did not answer".into()))?;
        if status != 200 {
            return Err(Error(format!("Turso answered {status}")));
        }
        turso::answer(&text, statements.len())
    }
}

/// It counts while it reads: a sender can leave out the length, or lie about it.
async fn read_body(request: &mut worker::Request) -> worker::Result<Option<Vec<u8>>> {
    let mut body = Vec::new();
    if request.inner().body().is_none() {
        return Ok(Some(body));
    }
    let mut stream = request.stream()?;
    while let Some(chunk) = stream.next().await {
        body.extend(chunk?);
        if body.len() > MAX_BODY {
            return Ok(None);
        }
    }
    Ok(Some(body))
}

#[event(fetch)]
async fn fetch(
    mut incoming: worker::Request,
    env: Env,
    _: worker::Context,
) -> worker::Result<worker::Response> {
    let url = incoming.url()?;
    let response = match read_body(&mut incoming).await? {
        None => Failure::code(413, "TOO_LARGE", "Too large").into(),
        Some(body) => {
            let request = Request {
                method: incoming.method().to_string(),
                origin: url.origin().ascii_serialization(),
                path: url.path().into(),
                headers: incoming.headers().entries().collect(),
                body,
            };
            let db = Turso {
                endpoint: turso::endpoint(&env.secret("TURSO_DATABASE_URL")?.to_string()),
                token: env.secret("TURSO_AUTH_TOKEN")?.to_string(),
            };
            let secret = env.secret("AUTH_SECRET")?.to_string();
            handle(
                &request,
                &Context {
                    db: &db,
                    secret: &secret,
                    now: Date::now().as_millis() as i64,
                },
            )
            .await
        }
    };
    answer(response)
}

fn answer(response: Response) -> worker::Result<worker::Response> {
    let headers = Headers::new();
    for (name, value) in &response.headers {
        headers.append(name, value)?;
    }
    Ok(worker::Response::ok(response.body)?
        .with_status(response.status)
        .with_headers(headers))
}
