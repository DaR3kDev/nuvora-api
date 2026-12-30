use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select,
};

use super::domain::{Current, Funds, Movement, Pocket};
use crate::infrastructure::database::entities::pocket_movements::{self, Column as Moved};
use crate::infrastructure::database::entities::pockets::{Column, Entity, Relation};
use crate::infrastructure::database::entities::{accounts, salary_parts};
use crate::infrastructure::database::query::{
    ask, build, case, exists, insert as insert_row, no_case, of, subquery,
};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};
use crate::infrastructure::security::cipher::{Cipher, Field, is_sealed};
use crate::modules::Done;
use crate::modules::accounts::balances::{account_balance, account_reserved, pocket_balance};
use crate::shared::utils::bogota_day;

pub const NAMES: [&str; 12] = [
    "id",
    "name",
    "description",
    "accountId",
    "accountName",
    "goalAmount",
    "deadline",
    "status",
    "autoAmount",
    "autoDay",
    "incomePercent",
    "balance",
];

/// The place of what is encrypted in `NAMES`, `SAVED`, `MOVEMENT_NAMES` and `SAVED_MOVEMENT`.
pub const SEALED: [(usize, Field); 1] = [(2, Field::PocketDescription)];
pub const SAVED_SEALED: [(usize, Field); 1] = [(1, Field::PocketDescription)];
pub const MOVEMENT_SEALED: [(usize, Field); 1] = [(8, Field::PocketNote)];
pub const SAVED_MOVEMENT_SEALED: [(usize, Field); 1] = [(4, Field::PocketNote)];

/// How many old ones are encrypted at once. The rest wait for the next time.
const MAX_SEALED: usize = 100;

/// The id and the text of the rows from before they were encrypted.
fn plain(rows: &[Row], place: usize) -> Result<Vec<(&str, &str)>, Error> {
    let texts = rows.iter().map(|row| Ok((row.text(0)?, row.text(place)?)));
    let mut plain = texts.collect::<Result<Vec<_>, Error>>()?;
    plain.retain(|(_, text)| !text.is_empty() && !is_sealed(text));
    plain.truncate(MAX_SEALED);
    Ok(plain)
}

/// Encrypts the ones of `select_all` that were not, unless somebody changed them.
pub fn seal_descriptions(who: &Who, rows: &[Row], cipher: &Cipher) -> Done<Vec<Statement>> {
    let mut statements = vec![];
    for (id, text) in plain(rows, SEALED[0].0)? {
        let sealed = cipher.seal(Field::PocketDescription, text)?;
        statements.push(ask(Entity::update_many()
            .col_expr(Column::Description, sealed.into())
            .filter(Column::Id.eq(id))
            .filter(Column::Description.eq(text))
            .filter(mine(who, Column::UserId))));
    }
    Ok(statements)
}

/// The same with the ones of `select_movements`.
pub fn seal_notes(who: &Who, rows: &[Row], cipher: &Cipher) -> Done<Vec<Statement>> {
    let mut statements = vec![];
    for (id, text) in plain(rows, MOVEMENT_SEALED[0].0)? {
        let sealed = cipher.seal(Field::PocketNote, text)?;
        statements.push(ask(pocket_movements::Entity::update_many()
            .col_expr(Moved::Note, sealed.into())
            .filter(Moved::Id.eq(id))
            .filter(Moved::Note.eq(text))
            .filter(mine(who, Moved::UserId))));
    }
    Ok(statements)
}

fn select(who: &Who) -> Select<Entity> {
    let columns = [
        Column::GoalAmount,
        Column::Deadline,
        Column::Status,
        Column::AutoAmount,
        Column::AutoDay,
        Column::IncomePercent,
    ];
    Entity::find()
        .select_only()
        .columns([
            Column::Id,
            Column::Name,
            Column::Description,
            Column::AccountId,
        ])
        .column(accounts::Column::Name)
        .columns(columns)
        .expr(pocket_balance())
        .join(JoinType::InnerJoin, Relation::Account.def())
        .filter(mine(who, Column::UserId))
}

pub fn select_all(who: &Who) -> Statement {
    ask(select(who).order_by(no_case(Column::Name.into_expr()), Order::Asc))
}

pub fn select_one(who: &Who, id: &str) -> Statement {
    ask(select(who).filter(Column::Id.eq(id)))
}

/// The account of a pocket.
fn account_of(id: &str) -> Expr {
    subquery(
        Entity::find()
            .select_only()
            .column(Column::AccountId)
            .filter(Column::Id.eq(id)),
    )
}

/// What the other pockets of an account ask for. `account` can be missing: the one of the pocket.
pub fn select_percents(who: &Who, id: &str, account: Option<&str>) -> Statement {
    let account = account.map_or_else(|| account_of(id), Expr::val);
    ask(Entity::find()
        .select_only()
        .column(Column::IncomePercent)
        .filter(mine(who, Column::UserId))
        .filter(Column::AccountId.into_expr().eq(account))
        .filter(Column::Id.ne(id))
        .filter(Column::Status.is_in(["active", "paused"])))
}

pub fn read_percents(rows: &[Row]) -> Result<Vec<f64>, Error> {
    rows.iter().map(|row| row.real(0)).collect()
}

pub const SAVED: [&str; 8] = [
    "name",
    "description",
    "accountId",
    "goalAmount",
    "deadline",
    "autoAmount",
    "autoDay",
    "incomePercent",
];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved(who: &Who, id: &str) -> Statement {
    let columns = [
        Column::Name,
        Column::Description,
        Column::AccountId,
        Column::GoalAmount,
        Column::Deadline,
        Column::AutoAmount,
        Column::AutoDay,
        Column::IncomePercent,
    ];
    ask(Entity::find()
        .select_only()
        .columns(columns)
        .expr(mine(who, Column::UserId))
        .filter(Column::Id.eq(id)))
}

pub fn select_current(who: &Who, id: &str) -> Statement {
    ask(Entity::find()
        .select_only()
        .columns([Column::AccountId, Column::Status, Column::IncomePercent])
        .expr(pocket_balance())
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId)))
}

pub fn read_current(row: &Row) -> Result<Current, Error> {
    Ok(Current {
        account_id: row.text(0)?.into(),
        status: row.text(1)?.into(),
        income_percent: row.real(2)?,
        balance: row.integer(3)?,
    })
}

/// The contributions count from today.
fn auto_since(who: &Who, pocket: &Pocket) -> Option<String> {
    pocket.auto_amount.map(|_| bogota_day(who.now, 0))
}

/// Everything of it that can change, except since when it is automatic.
fn written(pocket: &Pocket, cipher: &Cipher) -> Done<[(Column, Expr); 7]> {
    let description = cipher.seal(Field::PocketDescription, &pocket.description)?;
    Ok([
        (Column::Name, (&pocket.name).into()),
        (Column::Description, description.into()),
        (Column::GoalAmount, pocket.goal_amount.into()),
        (Column::Deadline, pocket.deadline.clone().into()),
        (Column::AutoAmount, pocket.auto_amount.into()),
        (Column::AutoDay, pocket.auto_day.into()),
        (Column::IncomePercent, pocket.income_percent.into()),
    ])
}

pub fn insert(who: &Who, id: &str, pocket: &Pocket, cipher: &Cipher) -> Done<Statement> {
    let [name, description, goal, deadline, amount, day, percent] = written(pocket, cipher)?;
    Ok(build(&insert_row([
        (Column::Id, id.into()),
        (Column::UserId, owner(who)),
        (Column::AccountId, (&pocket.account_id).into()),
        name,
        description,
        goal,
        deadline,
        amount,
        day,
        percent,
        (Column::AutoSince, auto_since(who, pocket).into()),
    ])))
}

/// With another amount or day, the contributions start again from today.
pub fn update(who: &Who, id: &str, pocket: &Pocket, cipher: &Cipher) -> Done<Statement> {
    let is_the_same = Column::AutoAmount
        .into_expr()
        .is(pocket.auto_amount)
        .and(Column::AutoDay.into_expr().is(pocket.auto_day));
    let since = case(
        is_the_same,
        Column::AutoSince.into_expr(),
        auto_since(who, pocket),
    );
    Ok(build(
        Entity::update_many()
            .col_expr(Column::AutoSince, since)
            .filter(Column::Id.eq(id))
            .filter(mine(who, Column::UserId))
            .into_query()
            .values(written(pocket, cipher)?),
    ))
}

/// The account of a pocket, as `open::check` wants it.
pub fn select_account(who: &Who, id: &str) -> Statement {
    use accounts::Column;
    ask(accounts::Entity::find()
        .select_only()
        .columns([Column::Id, Column::Name, Column::Archived])
        .filter(Column::Id.into_expr().eq(account_of(id)))
        .filter(mine(who, Column::UserId)))
}

/// Months spent paused, completed or archived are not charged when it becomes active again.
pub fn set_status(who: &Who, id: &str, status: &str) -> Statement {
    let mut query = Entity::update_many()
        .col_expr(Column::Status, status.into())
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId));
    if status == "active" {
        let since = case(
            Column::AutoAmount.is_not_null(),
            bogota_day(who.now, 0),
            Column::AutoSince.into_expr(),
        );
        query = query.col_expr(Column::AutoSince, since);
    }
    ask(query)
}

/// What went in or out of a pocket.
fn moved(id: &str) -> Expr {
    Moved::FromPocketId.eq(id).or(Moved::ToPocketId.eq(id))
}

/// Only if it never held money. The second one gives its id if it was possible.
pub fn delete_unused(who: &Who, id: &str) -> [Statement; 2] {
    use salary_parts::Column as Part;
    let is_unused = || {
        exists(
            pocket_movements::Entity::find()
                .select_only()
                .column(Moved::Id)
                .filter(moved(id)),
        )
        .not()
    };
    [
        ask(salary_parts::Entity::update_many()
            .col_expr(Part::PocketId, Expr::null())
            .filter(Part::PocketId.eq(id))
            .filter(mine(who, Part::UserId))
            .filter(is_unused())),
        build(
            Entity::delete_many()
                .filter(Column::Id.eq(id))
                .filter(mine(who, Column::UserId))
                .filter(is_unused())
                .into_query()
                .returning_col(Column::Id),
        ),
    ]
}

pub fn select_exists(who: &Who, id: &str) -> Statement {
    ask(Entity::find()
        .select_only()
        .expr(Expr::val(1))
        .filter(Column::Id.eq(id))
        .filter(mine(who, Column::UserId)))
}

pub const MOVEMENT_NAMES: [&str; 10] = [
    "id",
    "type",
    "origin",
    "amount",
    "fromPocketId",
    "toPocketId",
    "fromName",
    "toName",
    "note",
    "date",
];

/// Everything that went in or out of a pocket, from the newest.
pub fn select_movements(who: &Who, id: &str) -> Statement {
    use pocket_movements::Relation;
    let columns = [
        Moved::Id,
        Moved::Type,
        Moved::Origin,
        Moved::Amount,
        Moved::FromPocketId,
        Moved::ToPocketId,
    ];
    let order = Expr::col((pocket_movements::Entity, "rowid"));
    ask(pocket_movements::Entity::find()
        .select_only()
        .columns(columns)
        .exprs(["giver", "receiver"].map(|pocket| of(pocket, Column::Name)))
        .columns([Moved::Note, Moved::Date])
        .join_as(JoinType::LeftJoin, Relation::From.def(), "giver")
        .join_as(JoinType::LeftJoin, Relation::To.def(), "receiver")
        .filter(mine(who, Moved::UserId))
        .filter(moved(id))
        .order_by_desc(Moved::Date)
        .order_by_desc(Moved::CreatedAt)
        .order_by_desc(order))
}

pub const SAVED_MOVEMENT: [&str; 5] = ["type", "fromPocketId", "toPocketId", "amount", "note"];

/// The one with that id, whoever it belongs to: see `is_repeated`.
pub fn select_saved_movement(who: &Who, id: &str) -> Statement {
    let columns = [
        Moved::Type,
        Moved::FromPocketId,
        Moved::ToPocketId,
        Moved::Amount,
        Moved::Note,
    ];
    ask(pocket_movements::Entity::find()
        .select_only()
        .columns(columns)
        .expr(mine(who, Moved::UserId))
        .filter(Moved::Id.eq(id)))
}

pub fn select_funds(who: &Who, id: Option<&String>) -> Statement {
    ask(Entity::find()
        .select_only()
        .columns([Column::Name, Column::Status, Column::AccountId])
        .expr(pocket_balance())
        .expr(account_balance().sub(account_reserved()))
        .join(JoinType::InnerJoin, Relation::Account.def())
        .filter(Column::Id.into_expr().eq(id.cloned()))
        .filter(mine(who, Column::UserId)))
}

pub fn read_funds(rows: &[Row]) -> Result<Option<Funds>, Error> {
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    Ok(Some(Funds {
        name: row.text(0)?.into(),
        status: row.text(1)?.into(),
        account_id: row.text(2)?.into(),
        balance: row.integer(3)?,
        available: row.integer(4)?,
    }))
}

pub fn insert_movement(
    who: &Who,
    id: &str,
    movement: &Movement,
    cipher: &Cipher,
) -> Done<Statement> {
    let note = cipher.seal(Field::PocketNote, &movement.note)?;
    Ok(build(&insert_row([
        (Moved::Id, id.into()),
        (Moved::UserId, owner(who)),
        (Moved::Type, movement.r#type.into()),
        (Moved::Origin, "manual".into()),
        (Moved::Amount, movement.amount.into()),
        (Moved::FromPocketId, movement.from_pocket_id.clone().into()),
        (Moved::ToPocketId, movement.to_pocket_id.clone().into()),
        (Moved::Note, note.into()),
        (Moved::Date, bogota_day(who.now, 0).into()),
    ])))
}
