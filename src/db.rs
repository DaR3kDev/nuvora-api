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

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

impl From<&String> for Value {
    fn from(text: &String) -> Self {
        Self::Text(text.clone())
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
    pub fn append(&mut self, text: &str) {
        self.sql.to_mut().push_str(text);
    }

    /// Adds a value, and gives the name to write in the text for it.
    pub fn add(&mut self, value: impl Into<Value>) -> String {
        self.values.push(value.into());
        format!("?{}", self.values.len())
    }
}

/// `sql!("SELECT 1 WHERE ?1 = ?2", a, b)`. The values always go apart from the text.
#[macro_export]
macro_rules! sql {
    ($text:expr $(, $value:expr)* $(,)?) => {
        $crate::db::Statement { sql: $text.into(), values: vec![$($crate::db::Value::from($value)),*] }
    };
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
            .ok_or_else(|| Error(format!("Column {place} is empty")))
    }

    pub fn maybe_text(&self, place: usize) -> Result<Option<&str>, Error> {
        match self.0.get(place) {
            Some(Value::Text(text)) => Ok(Some(text)),
            Some(Value::Null) => Ok(None),
            _ => Err(Error(format!("Column {place} is not a text"))),
        }
    }

    pub fn integer(&self, place: usize) -> Result<i64, Error> {
        match self.0.get(place) {
            Some(Value::Integer(number)) => Ok(*number),
            _ => Err(Error(format!("Column {place} is not a number"))),
        }
    }
}

/// What the database said, without the values that were sent to it.
#[derive(Debug)]
pub struct Error(pub String);

impl Error {
    /// Somebody else already has it: `column` is written as "table.column".
    pub fn repeats(&self, column: &str) -> bool {
        self.0.contains("UNIQUE constraint failed") && self.0.contains(column)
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
