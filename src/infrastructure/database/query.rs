//! How the queries are written: SeaORM writes them from the entities, and they go to the database as
//! any other statement, so several still take one trip.

use sea_orm::sea_query::{
    BinOper, Expr, ExprTrait, Func, FunctionCall, InsertStatement, IntoTableRef, Query,
    SelectStatement,
};
use sea_orm::{ColumnTrait, DbBackend, QueryTrait, StatementBuilder};

use super::{Statement, Value};

/// From what SeaORM writes.
pub fn build(statement: &impl StatementBuilder) -> Statement {
    let built = DbBackend::Sqlite.build(statement);
    let values = built.values.map(|values| values.0).unwrap_or_default();
    Statement {
        sql: built.sql.into(),
        values: values.into_iter().map(convert).collect(),
    }
}

/// `build`, from the query of an entity.
pub fn ask<Q>(query: Q) -> Statement
where
    Q: QueryTrait,
    Q::QueryStatement: StatementBuilder,
{
    build(&query.into_query())
}

fn convert(value: sea_orm::Value) -> Value {
    use sea_orm::Value as Sea;
    match value {
        Sea::String(text) => text.into(),
        Sea::BigInt(number) => number.into(),
        Sea::Double(number) => number.into(),
        Sea::Bool(yes) => yes.map(i64::from).into(),
        Sea::Int(number) => number.map(i64::from).into(),
        // A limit of rows.
        Sea::BigUnsigned(number) => number.map(u64::cast_signed).into(),
        other => unreachable!("no column is like {other:?}"),
    }
}

/// A row to write: each column with its value. The columns that are missing keep their default.
pub type Written<C, const N: usize> = [(C, Expr); N];

pub fn insert<C: ColumnTrait, const N: usize>(row: Written<C, N>) -> InsertStatement {
    let (columns, values): (Vec<_>, Vec<_>) = row.into_iter().unzip();
    into_table(columns).values_panic(values).take()
}

/// One row for each one that `source` finds.
pub fn insert_from<C: ColumnTrait, const N: usize>(
    row: Written<C, N>,
    mut source: SelectStatement,
) -> InsertStatement {
    let (columns, values): (Vec<_>, Vec<_>) = row.into_iter().unzip();
    source.exprs(values);
    into_table(columns)
        .select_from(source)
        .expect("each column has its value")
        .take()
}

fn into_table<C: ColumnTrait>(columns: Vec<C>) -> InsertStatement {
    let table = columns[0].entity_name().into_table_ref();
    Query::insert().into_table(table).columns(columns).take()
}

/// A column of a table that has another name in the query, because it is there twice.
pub fn of(alias: &'static str, column: impl ColumnTrait) -> Expr {
    Expr::col((alias, column))
}

pub fn same(one: impl ColumnTrait, other: impl ColumnTrait) -> Expr {
    one.into_expr().eq(other.into_expr())
}

pub fn case(condition: Expr, then: impl Into<Expr>, otherwise: impl Into<Expr>) -> Expr {
    Expr::case(condition, then).finally(otherwise).into()
}

pub fn or_zero(number: impl Into<Expr>) -> Expr {
    Func::coalesce([number.into(), Expr::val(0)]).into()
}

pub fn subquery(query: impl QueryTrait<QueryStatement = SelectStatement>) -> Expr {
    query.into_query().into()
}

pub fn exists(query: impl QueryTrait<QueryStatement = SelectStatement>) -> Expr {
    Expr::exists(query.into_query())
}

/// One text after another.
pub fn joined<const N: usize>(texts: [Expr; N]) -> Expr {
    let mut texts = texts.into_iter();
    let first = texts.next().unwrap_or_else(|| Expr::val(""));
    texts.fold(first, |before, text| {
        before.binary(BinOper::Custom("||"), text)
    })
}

/// To sort without minding capitals.
pub fn no_case(text: impl Into<Expr>) -> Expr {
    text.into()
        .binary(BinOper::Custom("COLLATE"), Expr::custom_keyword("NOCASE"))
}

/// The items of a list of JSON, as rows with this name.
pub const LIST: &str = "json_each";

pub fn list(json: String) -> SelectStatement {
    let items: FunctionCall = Func::cust(LIST).arg(json);
    Query::select().from_function(items, LIST).take()
}

/// Something of an item of `list`, such as "$.id" or "$[0]".
pub fn item(path: &'static str) -> Expr {
    Func::cust("json_extract")
        .arg(Expr::col((LIST, "value")))
        .arg(path)
        .into()
}
