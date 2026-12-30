use futures_util::StreamExt;
use worker::{Date, Env, Fetch, Headers, Method, RequestInit, event, wasm_bindgen::JsValue};

use crate::db::{Database, Error, Row, Statement};
use crate::http::{Failure, Request, Response};
use crate::passwords::Apart;
use crate::turso::Stream;
use crate::{Context, handle, turso};

/// In bytes. The largest request, a whole salary plan, takes far less.
const MAX_BODY: usize = 64 * 1024;

struct Turso {
    endpoint: String,
    token: String,
}

impl Turso {
    async fn ask(&self, stream: &Stream, body: String) -> worker::Result<(u16, String)> {
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        if !self.token.is_empty() {
            headers.set("authorization", &format!("Bearer {}", self.token))?;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_body(Some(JsValue::from_str(&body)));
        let mut answer = Fetch::Request(worker::Request::new_with_init(
            stream.endpoint.as_ref().unwrap_or(&self.endpoint),
            &init,
        )?)
        .send()
        .await?;
        Ok((answer.status_code(), answer.text().await?))
    }
}

impl Database for Turso {
    type Stream = Stream;

    async fn step(
        &self,
        stream: &mut Stream,
        statements: Vec<Statement>,
        end: bool,
    ) -> Result<Vec<Vec<Row>>, Error> {
        let question = turso::question(stream, &statements, end).to_string();
        let (status, text) = self
            .ask(stream, question)
            .await
            .map_err(|_| Error("Turso did not answer".into()))?;
        if status != 200 {
            return Err(Error(format!("Turso answered {status}")));
        }
        turso::answer(stream, &text, statements.len())
    }

    async fn undo(&self, stream: Stream) {
        if stream.baton.is_some() {
            // If it does not arrive, Turso undoes it by itself some seconds later.
            let _ = self.ask(&stream, turso::goodbye(&stream).to_string()).await;
        }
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
        None => Failure::said(413, "Eso es demasiado grande para guardarlo.").into(),
        Some(body) => {
            let request = Request {
                method: incoming.method().to_string(),
                origin: url.origin().ascii_serialization(),
                path: url.path().into(),
                query: url.query().unwrap_or_default().into(),
                headers: incoming.headers().entries().collect(),
                body,
            };
            let db = Turso {
                endpoint: turso::endpoint(&env.secret("TURSO_DATABASE_URL")?.to_string()),
                token: env.secret("TURSO_AUTH_TOKEN")?.to_string(),
            };
            let deriver = Apart(env.durable_object("PASSWORDS")?);
            let secret = env.secret("AUTH_SECRET")?.to_string();
            handle(
                &request,
                &Context {
                    db: &db,
                    deriver: &deriver,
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
