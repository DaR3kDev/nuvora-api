use std::collections::HashSet;

use sea_orm::sea_query::{Expr, ExprTrait, Func, OnConflict, Query, WindowStatement};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select, Value,
};
use serde_json::json;

use super::domain::{Effect, Imported, Transaction, What};
use super::search::{Search, amount_of, fold};
use crate::infrastructure::database::entities::transactions::{Column, Entity, Relation};
use crate::infrastructure::database::entities::{accounts, categories};
use crate::infrastructure::database::query::{
    ask, build, insert as insert_row, insert_from, item, joined, list,
};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};

pub const NAMES: [&str; 11] = [
    "id",
    "type",
    "amount",
    "accountId",
    "categoryId",
    "note",
    "date",
    "installments",
    "accountName",
    "categoryName",
    "categoryIcon",
];

/// From the newest.
fn select(who: &Who) -> Select<Entity> {
    let columns = [
        Column::Id,
        Column::Type,
        Column::Amount,
        Column::AccountId,
        Column::CategoryId,
        Column::Note,
        Column::Date,
        Column::Installments,
    ];
    Entity::find()
        .select_only()
        .columns(columns)
        .column(accounts::Column::Name)
        .columns([categories::Column::Name, categories::Column::Icon])
        .join(JoinType::InnerJoin, Relation::Account.def())
        .join(JoinType::InnerJoin, Relation::Category.def())
        .filter(mine(who, Column::UserId))
        .order_by_desc(Column::Date)
        .order_by_desc(Column::CreatedAt)
}

/// The ones between two days.
pub fn select_all(who: &Who, [first, last]: &[String; 2]) -> Statement {
    ask(select(who).filter(Column::Date.between(first, last)))
}

pub fn select_one(who: &Who, id: &str) -> Statement {
    ask(select(who).filter(Column::Id.eq(id)))
}

/// SQLite only knows the capital letters of English, and no accents.
fn folded(text: Expr) -> Expr {
    // Written in the query: as values, they would be hundreds.
    let letter = |one: String| Expr::Constant(Value::from(one));
    "áéíóúüñÁÉÍÓÚÜÑ"
        .chars()
        .fold(Func::lower(text).into(), |inside, one| {
            Func::cust("REPLACE")
                .arg(inside)
                .arg(letter(one.into()))
                .arg(letter(fold(&one.to_string())))
                .into()
        })
}

/// Only the ones that a search asks for, looking at those columns.
pub fn narrow<E: EntityTrait>(
    mut query: Select<E>,
    search: &Search,
    text: Expr,
    amount: impl ColumnTrait,
    date: impl ColumnTrait,
) -> Select<E> {
    let folded = folded(text);
    for word in &search.words {
        let place: Expr = Func::cust("INSTR").arg(folded.clone()).arg(word).into();
        let is_in_text = place.gt(0);
        query = query.filter(match amount_of(word) {
            Some(number) => is_in_text.or(amount.eq(number)),
            None => is_in_text,
        });
    }
    // A limit of zero is the same as none.
    let is_set = |limit: &i64| *limit > 0;
    let limits = [
        search.from.as_ref().map(|from| date.gte(from)),
        search.to.as_ref().map(|to| date.lte(to)),
        search.min.filter(is_set).map(|min| amount.gte(min)),
        search.max.filter(is_set).map(|max| amount.lte(max)),
    ];
    limits.into_iter().flatten().fold(query, Select::filter)
}

/// The totals count all of them, even those past the limit. Looking at each text is slow, so they
/// come with the rows instead of looking again.
pub fn search(who: &Who, search: &Search, max: usize) -> Statement {
    let mut query = select(who).limit(max as u64);
    let total = |kind| Func::sum(Column::Amount.into_expr()).filter(Column::Type.eq(kind));
    let everything = WindowStatement::new;
    QuerySelect::query(&mut query)
        .expr_window(Func::count(Column::Id.into_expr()), everything())
        .expr_window(total("income"), everything())
        .expr_window(total("expense"), everything());
    let names = [
        categories::Column::Name.into_expr(),
        accounts::Column::Name.into_expr(),
    ];
    let [category, account] = names;
    let note = Column::Note.into_expr();
    let text = joined([note, Expr::val(" "), category, Expr::val(" "), account]);
    query = narrow(query, search, text, Column::Amount, Column::Date);
    ask(match search.kind {
        Some("transfer") => query.filter(Expr::val(false)),
        Some("income") => query.filter(Column::Type.eq("income")),
        Some(_) => query.filter(Column::Type.eq("expense")),
        None => query,
    })
}

/// What `search` counts: how many, what came in and what went out.
pub fn read_totals(rows: &[Row]) -> Result<[i64; 3], Error> {
    let Some(row) = rows.first() else {
        return Ok([0; 3]);
    };
    let total = |place| Ok(row.maybe_integer(NAMES.len() + place)?.unwrap_or(0));
    Ok([total(0)?, total(1)?, total(2)?])
}

/// The category must be the user's, and of the same type. Otherwise it gives nothing.
pub fn select_category(who: &Who, what: &What) -> Statement {
    use categories::Column;
    ask(categories::Entity::find()
        .select_only()
        .expr(Expr::val(1))
        .filter(Column::Id.eq(&what.category_id))
        .filter(Column::Type.eq(what.r#type))
        .filter(mine(who, Column::UserId)))
}

pub const SAVED: [&str; 7] = [
    "type",
    "amount",
    "accountId",
    "categoryId",
    "note",
    "date",
    "installments",
];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved(who: &Who, id: &str) -> Statement {
    let columns = [
        Column::Type,
        Column::Amount,
        Column::AccountId,
        Column::CategoryId,
        Column::Note,
        Column::Date,
        Column::Installments,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .expr(Column::UserId.into_expr().is(owner(who)))
        .filter(Column::Id.eq(id)))
}

/// What `select_saved` found, if it is the user's.
pub fn read_effect(rows: &[Row]) -> Result<Option<Effect>, Error> {
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    if row.maybe_integer(SAVED.len())? != Some(1) {
        return Ok(None);
    }
    Ok(Some(Effect {
        r#type: row.text(0)?.into(),
        amount: row.integer(1)?,
        account_id: row.text(2)?.into(),
    }))
}

/// Everything of it that can change, except the installments.
fn written(what: &What, date: &str) -> [(Column, Expr); 6] {
    [
        (Column::Type, what.r#type.into()),
        (Column::Amount, what.amount.into()),
        (Column::AccountId, (&what.account_id).into()),
        (Column::CategoryId, (&what.category_id).into()),
        (Column::Note, (&what.note).into()),
        (Column::Date, date.into()),
    ]
}

pub fn insert(who: &Who, id: &str, new: &Transaction) -> Statement {
    let [kind, amount, account, category, note, date] = written(&new.what, &new.date);
    build(&insert_row([
        (Column::Id, id.into()),
        (Column::UserId, owner(who)),
        kind,
        amount,
        account,
        category,
        note,
        date,
        (Column::Installments, new.installments.unwrap_or(1).into()),
    ]))
}

pub fn update(who: &Who, id: &str, new: &Transaction) -> Statement {
    let mut query = Entity::update_many()
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId));
    // Older versions of the app do not send them.
    if let Some(installments) = new.installments {
        query = query.col_expr(Column::Installments, installments.into());
    }
    build(query.into_query().values(written(&new.what, &new.date)))
}

/// Gives its id if it was there.
pub fn delete(who: &Who, id: &str) -> Statement {
    build(
        Entity::delete_many()
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .into_query()
            .returning_col(Column::Id),
    )
}

/// The user, and the accounts and categories that an import can use.
pub fn select_own(who: &Who) -> Vec<Statement> {
    vec![
        build(Query::select().expr(owner(who))),
        ask(accounts::Entity::find()
            .select_only()
            .column(accounts::Column::Id)
            .filter(accounts::Column::Archived.eq(false))
            .filter(mine(who, accounts::Column::UserId))),
        ask(categories::Entity::find()
            .select_only()
            .columns([categories::Column::Id, categories::Column::Type])
            .filter(mine(who, categories::Column::UserId))),
    ]
}

/// What `select_own` found.
pub struct Own<'a> {
    pub user: &'a str,
    accounts: HashSet<&'a str>,
    categories: HashSet<(&'a str, &'a str)>,
}

impl<'a> Own<'a> {
    pub fn read(answers: &'a [Vec<Row>]) -> Result<Self, Error> {
        let accounts = answers[1].iter().map(|row| row.text(0));
        let categories = answers[2]
            .iter()
            .map(|row| Ok((row.text(0)?, row.text(1)?)));
        Ok(Self {
            user: answers[0][0].text(0)?,
            accounts: accounts.collect::<Result<_, _>>()?,
            categories: categories.collect::<Result<_, Error>>()?,
        })
    }

    pub fn has(&self, what: &What) -> bool {
        self.accounts.contains(what.account_id.as_str())
            && self
                .categories
                .contains(&(what.category_id.as_str(), what.r#type))
    }
}

/// Gives the ids of the ones that were not there.
pub fn insert_imported(who: &Who, movements: &[Imported]) -> Statement {
    let row = [
        (Column::Id, item("$.id")),
        (Column::UserId, owner(who)),
        (Column::Type, item("$.type")),
        (Column::Amount, item("$.amount")),
        (Column::AccountId, item("$.accountId")),
        (Column::CategoryId, item("$.categoryId")),
        (Column::Note, item("$.note")),
        (Column::Date, item("$.date")),
    ];
    // Without a condition, SQLite takes the "ON" of the conflict for the one of a join.
    let source = list(json!(movements).to_string())
        .and_where(Expr::val(true))
        .take();
    build(
        insert_from(row, source)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col(Column::Id),
    )
}

pub fn delete_all(who: &Who, ids: &[String]) -> Statement {
    ask(Entity::delete_many()
        .filter(mine(who, Column::UserId))
        .filter(Column::Id.is_in(ids)))
}
