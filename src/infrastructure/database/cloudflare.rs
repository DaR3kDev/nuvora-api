//! Turso, asked from Cloudflare.

use std::pin::pin;
use std::time::Duration;

use futures_util::future::{Either, select};
use worker::{AbortController, Delay, Fetch, Headers, Method, RequestInit, wasm_bindgen::JsValue};

use super::turso::{self, Stream};
use super::{Database, Error, Row, Statement};

/// Turso undoes a forgotten transaction after some five seconds, so waiting for one fits here.
const PATIENCE: Duration = Duration::from_secs(10);

pub struct Turso {
    pub endpoint: String,
    pub token: String,
}

impl Turso {
    /// The status and the text, or nothing when it takes too long.
    async fn ask(&self, stream: &Stream, body: &str) -> worker::Result<Option<(u16, String)>> {
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        if !self.token.is_empty() {
            headers.set("authorization", &format!("Bearer {}", self.token))?;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_body(Some(JsValue::from_str(body)));
        let request = Fetch::Request(worker::Request::new_with_init(
            stream.endpoint.as_ref().unwrap_or(&self.endpoint),
            &init,
        )?);
        let controller = AbortController::default();
        let signal = controller.signal();
        let answer = pin!(async {
            let mut answer = request.send_with_signal(&signal).await?;
            Ok((answer.status_code(), answer.text().await?))
        });
        match select(answer, pin!(Delay::from(PATIENCE))).await {
            Either::Left((answer, _)) => answer.map(Some),
            Either::Right(_) => {
                controller.abort();
                Ok(None)
            }
        }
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
        let mut answer = self.ask(stream, &question).await;
        let has_failed = match &answer {
            Ok(Some((status, _))) => *status >= 500,
            Ok(None) => false,
            Err(_) => true,
        };
        // Only what writes nothing: what does could have been saved without anybody knowing it.
        if has_failed && turso::only_reads(stream, &statements, end) {
            tracing::warn!("The database failed, asking again");
            answer = self.ask(stream, &question).await;
        }
        let (status, text) = answer
            .map_err(|_| Error::Unreachable)?
            .ok_or(Error::TooSlow)?;
        if status != 200 {
            return Err(Error::Status(status));
        }
        turso::answer(stream, &text, statements.len())
    }

    async fn undo(&self, stream: Stream) {
        if stream.baton.is_some() {
            // If it does not arrive, Turso undoes it by itself some seconds later.
            let _ = self
                .ask(&stream, &turso::goodbye(&stream).to_string())
                .await;
        }
    }
}
