//! What is asked to a database and what it answers, whichever one it is.

use std::borrow::Cow;

/// A value of SQLite. Dates are milliseconds and yes or no is 1 or 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    /// Only the percentages with decimals.
    Real(f64),
    Text(String),
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Self::Integer(number)
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Self::Real(number)
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

#[derive(Clone, Debug)]
pub struct Statement {
    pub sql: Cow<'static, str>,
    pub values: Vec<Value>,
}

impl Statement {
    /// Whether it leaves the database as it was.
    pub fn only_reads(&self) -> bool {
        let text = self.sql.trim_start();
        text.starts_with("SELECT") || text.starts_with("WITH")
    }
}

#[derive(Clone, Debug)]
pub struct Row(pub Vec<Value>);

impl Row {
    /// An object of JSON with the columns in order. A "?" at the end of a name tells that it is a
    /// yes or no, which SQLite keeps as 1 or 0.
    pub fn json(&self, names: &[&str]) -> serde_json::Value {
        let values = names.iter().zip(&self.0).map(|(name, value)| {
            let value = match value {
                Value::Null => serde_json::Value::Null,
                Value::Integer(number) if name.ends_with('?') => (*number != 0).into(),
                Value::Integer(number) => (*number).into(),
                Value::Real(number) => (*number).into(),
                Value::Text(text) => text.as_str().into(),
            };
            (name.trim_end_matches('?').to_owned(), value)
        });
        serde_json::Value::Object(values.collect())
    }

    pub fn maybe_integer(&self, place: usize) -> Result<Option<i64>, Error> {
        match self.0.get(place) {
            Some(Value::Null) => Ok(None),
            _ => self.integer(place).map(Some),
        }
    }

    pub fn real(&self, place: usize) -> Result<f64, Error> {
        match self.0.get(place) {
            Some(Value::Real(number)) => Ok(*number),
            _ => self.integer(place).map(|number| number as f64),
        }
    }

    pub fn text(&self, place: usize) -> Result<&str, Error> {
        self.maybe_text(place)?
            .ok_or_else(|| Error::Unexpected(format!("column {place} is empty")))
    }

    pub fn maybe_text(&self, place: usize) -> Result<Option<&str>, Error> {
        match self.0.get(place) {
            Some(Value::Text(text)) => Ok(Some(text)),
            Some(Value::Null) => Ok(None),
            _ => Err(Error::Unexpected(format!("column {place} is not a text"))),
        }
    }

    pub fn integer(&self, place: usize) -> Result<i64, Error> {
        match self.0.get(place) {
            Some(Value::Integer(number)) => Ok(*number),
            _ => Err(Error::Unexpected(format!("column {place} is not a number"))),
        }
    }
}

/// Why the database did not do something. Never has the values that were sent to it.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the database did not answer")]
    Unreachable,
    #[error("the database took too long")]
    TooSlow,
    #[error("the database answered {0}")]
    Status(u16),
    /// In its own words.
    #[error("the database refused it: {0}")]
    Refused(String),
    #[error("the database answered something else: {0}")]
    Unexpected(String),
}

impl Error {
    /// Somebody else already has it: `column` is written as "table.column".
    pub fn repeats(&self, column: &str) -> bool {
        matches!(self, Self::Refused(reason)
            if reason.contains("UNIQUE constraint failed") && reason.contains(column))
    }
}

// Cloudflare runs each request on one thread, so nothing here has to move to another.
#[allow(async_fn_in_trait)]
pub trait Database {
    /// What it needs to remember between the trips of one transaction.
    type Stream: Default;

    /// Part of a transaction, which starts with the first one and is saved with the one that ends it.
    /// After a failure nothing is saved, and it can only be undone.
    async fn step(
        &self,
        stream: &mut Self::Stream,
        statements: Vec<Statement>,
        end: bool,
    ) -> Result<Vec<Vec<Row>>, Error>;

    /// Leaves everything as it was. Without this, the database waits some seconds for the rest, and
    /// nobody else can write.
    async fn undo(&self, stream: Self::Stream);

    /// All of them or none, in one trip. Gives the rows of each one.
    async fn run(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>, Error> {
        self.step(&mut Self::Stream::default(), statements, true)
            .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_column_is_only_read_as_what_it_is() {
        let row = Row(vec![
            Value::Null,
            Value::Integer(50),
            Value::Real(33.33),
            Value::Text("a".into()),
        ]);
        assert_eq!(row.maybe_integer(0).unwrap(), None);
        assert_eq!(row.maybe_integer(1).unwrap(), Some(50));
        // SQLite keeps 50.0 as 50.
        assert_eq!(row.real(1).unwrap(), 50.0);
        assert_eq!(row.real(2).unwrap(), 33.33);
        assert_eq!(row.maybe_text(0).unwrap(), None);
        assert_eq!(row.text(3).unwrap(), "a");
        assert!(row.text(0).is_err());
        assert!(row.text(1).is_err());
        assert!(row.integer(0).is_err());
        assert!(row.integer(3).is_err());
        // One that was not asked for is not an empty one.
        assert!(row.maybe_integer(4).is_err());
        assert!(row.maybe_text(4).is_err());
    }

    #[test]
    fn a_yes_or_no_is_told_by_its_name() {
        let row = Row(vec![
            Value::Integer(1),
            Value::Integer(0),
            Value::Integer(1),
        ]);
        assert_eq!(
            row.json(&["archived?", "active?", "amount"]),
            json!({ "archived": true, "active": false, "amount": 1 })
        );
    }

    #[test]
    fn only_a_repeated_value_of_that_column_repeats() {
        let refused = |text: &str| Error::Refused(text.into());
        let taken = refused("UNIQUE constraint failed: users.username");
        assert!(taken.repeats("users.username"));
        assert!(!taken.repeats("users.id"));
        assert!(!refused("CHECK constraint failed: users.username").repeats("users.username"));
        assert!(!Error::TooSlow.repeats("users.username"));
    }
}
