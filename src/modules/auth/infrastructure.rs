use sea_orm::sea_query::{Expr, ExprTrait, InsertStatement, OnConflict, Query};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select,
};
use serde_json::json;

use super::domain::Client;
use super::domain::attempts::{Attempts, LONGEST, Limit};
use super::domain::session::Session;
use crate::infrastructure::database::entities::sessions::{Column, Entity, Relation};
use crate::infrastructure::database::entities::{
    categories, credentials, rate_limits, recovery_codes, users,
};
use crate::infrastructure::database::query::{
    Written, ask, build, case, exists, insert as insert_row, insert_from, item, list, same,
    subquery,
};
use crate::infrastructure::database::{Error, Row, Statement};
use crate::infrastructure::security::cipher::{Cipher, Field};
use crate::modules::Done;
use crate::modules::users::domain::User;
use crate::modules::users::infrastructure::{COLUMNS, read as read_columns};
use crate::shared::utils::random;

/// Counted before looking at the password, and in one step: many at once do not slip through.
/// Going on trying does not make the wait longer.
pub fn count_attempt(key: &str, limit: &Limit, now: i64) -> Statement {
    count(insert_row(first_attempt(key, now)), limit, now)
}

/// The one of a user, after counting the one of the address it comes from. An address that already
/// has to wait does not count: it would leave the user out without even guessing.
pub fn count_attempt_from(
    address: &str,
    address_limit: &Limit,
    key: &str,
    limit: &Limit,
    now: i64,
) -> Statement {
    use rate_limits::Column;
    let source = rate_limits::Entity::find()
        .select_only()
        .filter(Column::Key.eq(address))
        .filter(Column::Count.lte(address_limit.max))
        .into_query();
    count(insert_from(first_attempt(key, now), source), limit, now)
}

fn first_attempt(key: &str, now: i64) -> Written<rate_limits::Column, 4> {
    use rate_limits::Column;
    [
        (Column::Id, key.into()),
        (Column::Key, key.into()),
        (Column::Count, 1.into()),
        (Column::LastRequest, now.into()),
    ]
}

fn count(mut attempt: InsertStatement, limit: &Limit, now: i64) -> Statement {
    use rate_limits::Column;
    let is_over = Column::LastRequest.lte(now - limit.window);
    let count = case(is_over.clone(), 1, Column::Count.into_expr().add(1));
    let last = case(
        is_over.or(Column::Count.lt(limit.max)),
        now,
        Column::LastRequest.into_expr(),
    );
    let again = OnConflict::column(Column::Key)
        .values([(Column::Count, count), (Column::LastRequest, last)])
        .to_owned();
    build(
        attempt
            .on_conflict(again)
            .returning(Query::returning().columns([Column::Count, Column::LastRequest])),
    )
}

pub fn read_attempts(rows: &[Row]) -> Result<Attempts, Error> {
    let row = rows
        .first()
        .ok_or_else(|| Error::Unexpected("the attempt was not counted".into()))?;
    Ok(Attempts {
        count: row.integer(0)?,
        last: row.integer(1)?,
    })
}

/// The ones of everybody that no longer matter.
pub fn forget_attempts(now: i64) -> Statement {
    ask(rate_limits::Entity::delete_many()
        .filter(rate_limits::Column::LastRequest.lt(now - LONGEST)))
}

pub fn forget_attempts_of(key: &str) -> Statement {
    ask(rate_limits::Entity::delete_many().filter(rate_limits::Column::Key.eq(key)))
}

fn row_of(session: &Session, cipher: &Cipher) -> Done<Written<Column, 8>> {
    let [address, agent] = sealed(session, cipher)?;
    Ok([
        (Column::Id, (&session.id).into()),
        (Column::Token, (&session.token).into()),
        (Column::UserId, (&session.user_id).into()),
        (Column::ExpiresAt, session.expires_at.into()),
        (Column::IpAddress, address.into()),
        (Column::UserAgent, agent.into()),
        (Column::CreatedAt, session.created_at.into()),
        (Column::UpdatedAt, session.updated_at.into()),
    ])
}

/// Its address and its device.
fn sealed(session: &Session, cipher: &Cipher) -> Done<[String; 2]> {
    Ok([
        cipher.seal(Field::SessionAddress, &session.address)?,
        cipher.seal(Field::SessionAgent, &session.user_agent)?,
    ])
}

pub fn insert(session: &Session, cipher: &Cipher) -> Done<Statement> {
    Ok(build(&insert_row(row_of(session, cipher)?)))
}

/// Gives its id, or nothing if the password of the user is no longer that one.
pub fn insert_confirmed(session: &Session, hash: &str, cipher: &Cipher) -> Done<Statement> {
    use credentials::Column as Credential;
    let source = credentials::Entity::find()
        .select_only()
        .filter(Credential::UserId.eq(&session.user_id))
        .filter(Credential::ProviderId.eq("credential"))
        .filter(Credential::Password.eq(hash))
        .into_query();
    let row = row_of(session, cipher)?;
    Ok(build(insert_from(row, source).returning_col(Column::Id)))
}

/// The ones of everybody that ended by themselves: who does not come back would leave an address
/// and a device here forever.
pub fn forget_ended(now: i64) -> Statement {
    ask(Entity::delete_many().filter(Column::ExpiresAt.lte(now)))
}

fn open(token: &str, now: i64) -> Select<Entity> {
    Entity::find()
        .select_only()
        .filter(Column::Token.eq(token))
        .filter(Column::ExpiresAt.gt(now))
}

/// The user of an open one.
fn user_of(token: &str, now: i64) -> Expr {
    subquery(open(token, now).column(Column::UserId))
}

/// An open one, with its user.
pub fn select(token: &str, now: i64) -> Statement {
    let columns = [
        Column::Id,
        Column::ExpiresAt,
        Column::IpAddress,
        Column::UserAgent,
        Column::CreatedAt,
        Column::UpdatedAt,
    ];
    ask(open(token, now)
        .columns(COLUMNS)
        .columns(columns)
        .join(JoinType::InnerJoin, Relation::User.def()))
}

/// What `select` found.
pub fn read(rows: &[Row], token: &str, cipher: &Cipher) -> Done<Option<(Session, User)>> {
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let user = read_columns(row, cipher)?;
    let at = COLUMNS.len();
    let session = Session {
        id: row.text(at)?.into(),
        token: token.into(),
        user_id: user.id.clone(),
        expires_at: row.integer(at + 1)?,
        address: cipher.open(
            Field::SessionAddress,
            row.maybe_text(at + 2)?.unwrap_or_default(),
        )?,
        user_agent: cipher.open(
            Field::SessionAgent,
            row.maybe_text(at + 3)?.unwrap_or_default(),
        )?,
        created_at: row.integer(at + 4)?,
        updated_at: row.integer(at + 5)?,
    };
    Ok(Some((session, user)))
}

/// The ones from before are encrypted here: each one is renewed or ends in a few days.
pub fn renew(session: &Session, cipher: &Cipher) -> Done<Statement> {
    let [address, agent] = sealed(session, cipher)?;
    Ok(ask(Entity::update_many()
        .col_expr(Column::IpAddress, address.into())
        .col_expr(Column::UserAgent, agent.into())
        .col_expr(Column::ExpiresAt, session.expires_at.into())
        .col_expr(Column::UpdatedAt, session.updated_at.into())
        .filter(Column::Id.eq(&session.id))))
}

pub fn delete(token: &str) -> Statement {
    ask(Entity::delete_many().filter(Column::Token.eq(token)))
}

pub fn delete_all(user_id: &str) -> Statement {
    ask(Entity::delete_many().filter(Column::UserId.eq(user_id)))
}

/// The user, and the hash of their password. In each one, `username` is already without accents or
/// capitals.
pub fn select_user(username: &str) -> Statement {
    let mut query = users::Entity::find()
        .select_only()
        .columns(COLUMNS)
        .column(credentials::Column::Password)
        .filter(users::Column::Username.eq(username));
    QuerySelect::query(&mut query).inner_join(
        credentials::Entity,
        same(credentials::Column::UserId, users::Column::Id)
            .and(credentials::Column::ProviderId.eq("credential")),
    );
    ask(query)
}

/// What `select_user` found.
pub fn read_user<'a>(row: &'a Row, cipher: &Cipher) -> Done<(User, Option<&'a str>)> {
    Ok((read_columns(row, cipher)?, row.maybe_text(COLUMNS.len())?))
}

/// From where they are already inside.
pub fn select_addresses(username: &str, now: i64) -> Statement {
    ask(Entity::find()
        .select_only()
        .column(Column::IpAddress)
        .join(JoinType::InnerJoin, Relation::User.def())
        .filter(users::Column::Username.eq(username))
        .filter(Column::ExpiresAt.gt(now)))
}

/// Whether the one that asks is one of `select_addresses`.
pub fn is_known(rows: &[Row], client: &Client, cipher: &Cipher) -> bool {
    let Some(address) = &client.address else {
        return false;
    };
    rows.iter().any(|row| {
        row.text(0).is_ok_and(|saved| {
            let saved = cipher.open(Field::SessionAddress, saved);
            saved.is_ok_and(|saved| saved == *address)
        })
    })
}

/// Whoever already has that username.
pub fn select_taken(username: &str) -> Statement {
    ask(users::Entity::find()
        .select_only()
        .expr(Expr::val(1))
        .filter(users::Column::Username.eq(username)))
}

/// `hash` is the one of their password.
pub fn insert_user(user: &User, hash: &str, cipher: &Cipher) -> Done<Vec<Statement>> {
    let name = cipher.seal(Field::UserName, &user.name)?;
    let who = [
        (users::Column::Id, (&user.id).into()),
        (users::Column::Name, name.into()),
        (users::Column::Username, user.username.clone().into()),
        (users::Column::MonthStart, 1.into()),
        (users::Column::CreatedAt, user.created_at.into()),
        (users::Column::UpdatedAt, user.created_at.into()),
    ];
    let password = [
        (credentials::Column::Id, random::id()?.into()),
        (credentials::Column::UserId, (&user.id).into()),
        (credentials::Column::AccountId, (&user.id).into()),
        (credentials::Column::ProviderId, "credential".into()),
        (credentials::Column::Password, hash.into()),
        (credentials::Column::CreatedAt, user.created_at.into()),
        (credentials::Column::UpdatedAt, user.created_at.into()),
    ];
    let mut statements = vec![build(&insert_row(who)), build(&insert_row(password))];
    statements.push(starting_categories(&user.id)?);
    Ok(statements)
}

const CATEGORIES: [(&str, &str, &str); 9] = [
    ("Salario", "income", "work"),
    ("Otros ingresos", "income", "savings"),
    ("Mercado", "expense", "cart"),
    ("Restaurantes", "expense", "food"),
    ("Transporte", "expense", "transport"),
    ("Vivienda", "expense", "home"),
    ("Servicios", "expense", "bills"),
    ("Salud", "expense", "health"),
    ("Otros gastos", "expense", "other"),
];

/// What a new user finds. Records without owner stay without one: they may be of somebody else.
fn starting_categories(user_id: &str) -> Done<Statement> {
    let categories = CATEGORIES
        .map(|(name, kind, icon)| random::uuid().map(|id| json!([id, name, kind, icon])))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let starting = [
        (categories::Column::Id, item("$[0]")),
        (categories::Column::Name, item("$[1]")),
        (categories::Column::Type, item("$[2]")),
        (categories::Column::Icon, item("$[3]")),
        (categories::Column::UserId, user_id.into()),
    ];
    let source = list(json!(categories).to_string());
    Ok(build(&insert_from(starting, source)))
}

/// A new code, which replaces the previous one.
pub fn save_code(user_id: &str, hash: &str, now: i64) -> Statement {
    use recovery_codes::Column;
    let row = [
        (Column::UserId, user_id.into()),
        (Column::Hash, hash.into()),
        (Column::CreatedAt, now.into()),
    ];
    let again = OnConflict::column(Column::UserId)
        .update_columns([Column::Hash, Column::CreatedAt])
        .to_owned();
    build(insert_row(row).on_conflict(again))
}

pub fn forget_code(user_id: &str) -> Statement {
    ask(recovery_codes::Entity::delete_many().filter(recovery_codes::Column::UserId.eq(user_id)))
}

/// The id of the user, if that is the hash of their code.
pub fn select_by_code(username: &str, hash: &str) -> Statement {
    ask(recovery_codes::Entity::find()
        .select_only()
        .column(users::Column::Id)
        .join(JoinType::InnerJoin, recovery_codes::Relation::User.def())
        .filter(users::Column::Username.eq(username))
        .filter(recovery_codes::Column::Hash.eq(hash)))
}

/// Changes the password with a code, replaces the code and leaves only one session. The first one
/// gives nothing if the code had been used, and then the rest changes nothing.
pub fn recover(
    session: &Session,
    used: &str,
    next: &str,
    password: &str,
    cipher: &Cipher,
) -> Done<Vec<Statement>> {
    use credentials::Column as Credential;
    use recovery_codes::Column as Code;
    let (user_id, now) = (&session.user_id, session.created_at);
    let was_replaced = || {
        exists(
            recovery_codes::Entity::find()
                .select_only()
                .column(Code::UserId)
                .filter(Code::UserId.eq(user_id))
                .filter(Code::Hash.eq(next)),
        )
    };
    Ok(vec![
        // Replacing it is what uses it up: of two at once, only one finds it. The other one does
        // not find its next code below, so it changes nothing.
        build(
            recovery_codes::Entity::update_many()
                .col_expr(Code::Hash, next.into())
                .col_expr(Code::CreatedAt, now.into())
                .filter(Code::UserId.eq(user_id))
                .filter(Code::Hash.eq(used))
                .into_query()
                .returning_col(Code::UserId),
        ),
        ask(credentials::Entity::update_many()
            .col_expr(Credential::Password, password.into())
            .col_expr(Credential::UpdatedAt, now.into())
            .filter(Credential::UserId.eq(user_id))
            .filter(Credential::ProviderId.eq("credential"))
            .filter(was_replaced())),
        insert(session, cipher)?,
        // All but the new one or, if the code had been used, only the new one.
        ask(Entity::delete_many()
            .filter(Column::UserId.eq(user_id))
            .filter(Column::Id.eq(&session.id).ne(was_replaced()))),
    ])
}

/// Where the user of a session is signed in. The one that asks goes first.
pub fn select_devices(token: &str, now: i64) -> Statement {
    ask(Entity::find()
        .select_only()
        .columns([Column::Id, Column::UserAgent])
        .expr(Column::Token.eq(token))
        .columns([Column::CreatedAt, Column::UpdatedAt])
        .filter(Column::ExpiresAt.gt(now))
        .filter(Column::UserId.into_expr().eq(user_of(token, now)))
        .order_by(Column::Token.eq(token), Order::Desc)
        .order_by_desc(Column::UpdatedAt))
}

/// Closes another one of the same user. The first answer tells whether it is the one that asks, and
/// the second one gives its id if it was open.
pub fn close(token: &str, id: &str, now: i64) -> Vec<Statement> {
    vec![
        ask(open(token, now).expr(Column::Id.eq(id))),
        build(
            Entity::delete_many()
                .filter(Column::Id.eq(id))
                .filter(Column::Token.ne(token))
                .filter(Column::UserId.into_expr().eq(user_of(token, now)))
                .into_query()
                .returning_col(Column::Id),
        ),
    ]
}

/// All of them, except the one that asks. The first answer is empty if it was not open.
pub fn close_others(token: &str, now: i64) -> Vec<Statement> {
    vec![
        ask(open(token, now).expr(Expr::val(1))),
        ask(Entity::delete_many()
            .filter(Column::Token.ne(token))
            .filter(Column::UserId.into_expr().eq(user_of(token, now)))),
    ]
}
