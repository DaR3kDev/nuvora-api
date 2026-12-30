/// A value of SQLite. The database has no others: dates are milliseconds and yes or no is 1 or 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Text(String),
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Self::Integer(number)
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

#[derive(Debug)]
pub struct Statement {
    pub sql: &'static str,
    pub values: Vec<Value>,
}

/// `sql!("SELECT 1 WHERE ?1 = ?2", a, b)`. The values always go apart from the text.
#[macro_export]
macro_rules! sql {
    ($text:expr $(, $value:expr)* $(,)?) => {
        $crate::db::Statement { sql: $text, values: vec![$($crate::db::Value::from($value)),*] }
    };
}

#[derive(Clone, Debug)]
pub struct Row(pub Vec<Value>);

impl Row {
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
    /// All of them or none, in one trip. Gives the rows of each one.
    async fn run(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>, Error>;
}
