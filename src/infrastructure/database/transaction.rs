//! The records of one person. Nothing here can read or write the ones of somebody else.

use sea_orm::sea_query::{Expr, ExprTrait, OnConflict, Query};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect, QueryTrait, Select};

use super::entities::sessions::{Column, Entity};
use super::query::{Written, ask, build, subquery};
use super::{Database, Row, Statement};
use crate::infrastructure::security::cipher::Cipher;
use crate::shared::Failure;

/// The session of a request, before knowing whether it is still open.
pub struct Who {
    pub token: String,
    pub now: i64,
}

fn session(who: &Who) -> Select<Entity> {
    Entity::find()
        .select_only()
        .filter(Column::Token.eq(&who.token))
        .filter(Column::ExpiresAt.gt(who.now))
}

/// The user of the session, inside a query. Asking for it there saves a trip to the database, and
/// gives nothing when the session has ended.
pub fn owner(who: &Who) -> Expr {
    subquery(session(who).column(Column::UserId))
}

/// Only what belongs to who asks. `column` is the one of the table with its user.
pub fn mine(who: &Who, column: impl ColumnTrait) -> Expr {
    column.into_expr().eq(owner(who))
}

/// `insert`, with the user in `column`. It does nothing when the session has ended, when `condition`
/// is not true, or when there is already one with that id.
pub fn insert_mine<C: ColumnTrait, const N: usize>(
    who: &Who,
    column: C,
    row: Written<C, N>,
    condition: Option<Expr>,
) -> Statement {
    let (mut columns, mut values): (Vec<_>, Vec<_>) = row.into_iter().unzip();
    columns.push(column);
    values.push(Column::UserId.into_expr());
    let mut source = session(who).into_query();
    source.exprs(values).and_where_option(condition);
    build(
        Query::insert()
            .into_table(column.entity_name())
            .columns(columns)
            .select_from(source)
            .expect("each column has its value")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    )
}

fn is_open(who: &Who) -> Statement {
    ask(session(who).expr(Expr::val(1)))
}

/// What the rest found only counts if the session was open.
fn check_open(mut answers: Vec<Vec<Row>>) -> Result<Vec<Vec<Row>>, Failure> {
    if answers.remove(0).is_empty() {
        return Err(Failure::SIGNED_OUT);
    }
    Ok(answers)
}

/// How the use cases reach the database, without knowing how the request came.
pub struct Records<'a, D> {
    pub who: Who,
    pub cipher: &'a Cipher,
    db: &'a D,
}

impl<'a, D: Database> Records<'a, D> {
    pub fn new(who: Who, db: &'a D, cipher: &'a Cipher) -> Self {
        Self { who, cipher, db }
    }

    /// Everything in one trip: all of it or nothing. What it writes has to depend on `owner`,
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
