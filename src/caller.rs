//! Who asks for their records. Nothing here can read or write the ones of somebody else.

use serde_json::Value as Json;

use crate::Context;
use crate::auth::token_of;
use crate::db::{Database, Row, Statement};
use crate::http::{Failure, Request};
use crate::rules::month::Month;
use crate::sql;

/// The session of a request, before knowing whether it is still open.
pub struct Who {
    pub token: String,
    pub now: i64,
}

/// The user of the session, inside a statement of `mine!`. Asking for it there saves a trip to the
/// database, and gives nothing when the session has ended.
#[macro_export]
macro_rules! owner {
    () => {
        "(SELECT user_id FROM auth_sessions WHERE token = ?1 AND expires_at > ?2)"
    };
}

/// A statement about the records of who asks: `mine!(who, ["SELECT id FROM debts WHERE id = ?3 AND
/// user_id = ", owner!()], id)`. The first two values are for `owner!`, so its own start at ?3.
#[macro_export]
macro_rules! mine {
    ($who:expr, [$($text:expr),+ $(,)?] $(, $value:expr)* $(,)?) => {
        $crate::sql!(concat!($($text),+), &$who.token, $who.now $(, $value)*)
    };
}

fn is_open(who: &Who) -> Statement {
    sql!(
        "SELECT 1 FROM auth_sessions WHERE token = ?1 AND expires_at > ?2",
        &who.token,
        who.now
    )
}

/// What the rest found only counts if the session was open.
fn check_open(mut answers: Vec<Vec<Row>>) -> Result<Vec<Vec<Row>>, Failure> {
    if answers.remove(0).is_empty() {
        return Err(Failure::SIGNED_OUT);
    }
    Ok(answers)
}

pub struct Caller<'a, D> {
    pub who: Who,
    pub request: &'a Request,
    db: &'a D,
}

/// What a route answers: a text for the person when it is not possible.
pub type Answer = Result<Json, Failure>;

impl<'a, D: Database> Caller<'a, D> {
    pub fn new(request: &'a Request, context: &Context<'a, D>) -> Result<Self, Failure> {
        let token = token_of(request, context.secret)?.ok_or(Failure::SIGNED_OUT)?;
        let now = context.now;
        Ok(Self {
            who: Who { token, now },
            request,
            db: context.db,
        })
    }

    /// The one in the address.
    pub fn month(&self) -> Result<Month, Failure> {
        self.request
            .asked("month")
            .and_then(|month| Month::read(&month))
            .ok_or(Failure::said(400, "Usa el formato AAAA-MM para el mes."))
    }

    /// Everything in one trip: all of it or nothing. What it writes has to depend on `owner!`,
    /// because the session is checked at the same time.
    pub async fn run(&self, mut statements: Vec<Statement>) -> Result<Vec<Vec<Row>>, Failure> {
        statements.insert(0, is_open(&self.who));
        check_open(self.db.run(statements).await?)
    }

    /// For what has to look before it writes. Nobody else writes in the meantime, and a failure
    /// leaves everything as it was.
    pub async fn change<T>(
        &self,
        work: impl AsyncFnOnce(&mut Change<'_, D>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let mut change = Change {
            who: &self.who,
            db: self.db,
            stream: D::Stream::default(),
            waiting: vec![is_open(&self.who)],
            has_begun: false,
        };
        let result = work(&mut change).await;
        if result.is_ok() {
            if change.has_begun {
                self.db
                    .step(&mut change.stream, change.waiting, true)
                    .await?;
            }
        } else {
            self.db.undo(change.stream).await;
        }
        result
    }
}

pub struct Change<'a, D: Database> {
    pub who: &'a Who,
    db: &'a D,
    stream: D::Stream,
    waiting: Vec<Statement>,
    has_begun: bool,
}

impl<D: Database> Change<'_, D> {
    /// Goes with the next trip: the one of `read`, or the last one. Only after a `read`, which is
    /// what tells whether the session is open.
    pub fn write(&mut self, statement: Statement) {
        debug_assert!(self.has_begun);
        self.waiting.push(statement);
    }

    /// Sees what was written before.
    pub async fn read(&mut self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>, Failure> {
        let mut all = std::mem::take(&mut self.waiting);
        let before = all.len();
        all.extend(statements);
        let mut answers = self.db.step(&mut self.stream, all, false).await?;
        if !std::mem::replace(&mut self.has_begun, true) {
            return check_open(answers);
        }
        answers.drain(..before);
        Ok(answers)
    }
}
