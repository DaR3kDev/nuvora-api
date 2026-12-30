use sea_orm::sea_query::{Expr, ExprTrait, Func, Query, SelectStatement, UnionType};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select,
};

use super::domain::{MONTHS, Total};
use crate::infrastructure::database::entities::{
    accounts, categories, debt_payments, debts, pocket_movements, pockets, transactions, transfers,
};
use crate::infrastructure::database::query::{ask, build, case, of, or_zero};
use crate::infrastructure::database::transaction::{Who, mine};
use crate::infrastructure::database::{Error, Row, Statement};
use crate::infrastructure::security::cipher::Field;
use crate::modules::accounts::balances::{account_balance, account_reserved};

fn recorded(who: &Who, first: &str, last: &str) -> Select<transactions::Entity> {
    use transactions::Column;
    transactions::Entity::find()
        .select_only()
        .filter(Column::Date.between(first, last))
        .filter(mine(who, Column::UserId))
}

/// The money there is, what came in and went out between two days, and in what it went.
pub fn select_summary(who: &Who, [first, last]: &[String; 2]) -> Vec<Statement> {
    use categories::Column as Category;
    use transactions::Column;
    let total = |kind| or_zero(Func::sum(Column::Amount.into_expr()).filter(Column::Type.eq(kind)));
    vec![
        ask(accounts::Entity::find()
            .select_only()
            .expr(or_zero(account_balance().sum()))
            .expr(or_zero(account_reserved().sum()))
            .expr(accounts::Column::Id.count())
            .filter(mine(who, accounts::Column::UserId))),
        ask(recorded(who, first, last).exprs([total("income"), total("expense")])),
        ask(recorded(who, first, last)
            .columns([Category::Id, Category::Name, Category::Icon])
            .expr(Column::Amount.sum())
            .join(JoinType::InnerJoin, transactions::Relation::Category.def())
            .filter(Column::Type.eq("expense"))
            .group_by(Category::Id)
            .order_by(Column::Amount.sum(), Order::Desc)),
    ]
}

/// The totals of each category from the day `first`, by the last day of each month.
pub fn select_history(who: &Who, first: &str, ends: &[String; MONTHS]) -> Statement {
    use categories::Column as Category;
    use transactions::Column;
    let [one, two, three, four, five, last] = ends;
    let month: Expr = Expr::case(Column::Date.lte(one), 0)
        .case(Column::Date.lte(two), 1)
        .case(Column::Date.lte(three), 2)
        .case(Column::Date.lte(four), 3)
        .case(Column::Date.lte(five), 4)
        .finally(5)
        .into();
    ask(recorded(who, first, last)
        .expr_as(month, "month")
        .column(Column::Type)
        .expr(Column::Amount.sum())
        .columns([Category::Id, Category::Name])
        .join(JoinType::InnerJoin, transactions::Relation::Category.def())
        .group_by(Expr::col("month"))
        .group_by(Column::Type)
        .group_by(Category::Id))
}

pub fn read_total(row: &Row) -> Result<Total, Error> {
    Ok(Total {
        month: row.integer(0)? as usize,
        is_income: row.text(1)? == "income",
        amount: row.integer(2)?,
        category_id: row.text(3)?.into(),
        category: row.text(4)?.into(),
    })
}

/// The columns of `export::TITLES`, what is encrypted, and when it was recorded.
const EVERYTHING: [&str; 13] = [
    "date",
    "type",
    "amount",
    "account",
    "to_account",
    "category",
    "pocket",
    "to_pocket",
    "note",
    "person",
    "debt_note",
    "pocket_note",
    "created_at",
];

/// One kind of record, with those columns.
fn kind<E: EntityTrait>(query: Select<E>, values: [Expr; 13]) -> SelectStatement {
    let named = EVERYTHING.into_iter().zip(values);
    named
        .fold(query, |query, (name, value)| query.expr_as(value, name))
        .into_query()
}

fn movements(who: &Who) -> SelectStatement {
    use transactions::{Column, Relation};
    let query = transactions::Entity::find()
        .select_only()
        .join(JoinType::InnerJoin, Relation::Account.def())
        .join(JoinType::InnerJoin, Relation::Category.def())
        .filter(mine(who, Column::UserId));
    let values = [
        Column::Date.into_expr(),
        case(Column::Type.eq("income"), "Ingreso", "Gasto"),
        Column::Amount.into_expr(),
        accounts::Column::Name.into_expr(),
        Expr::null(),
        categories::Column::Name.into_expr(),
        Expr::null(),
        Expr::null(),
        Column::Note.into_expr(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Column::CreatedAt.into_expr(),
    ];
    kind(query, values)
}

fn between_accounts(who: &Who) -> SelectStatement {
    use transfers::{Column, Relation};
    let query = transfers::Entity::find()
        .select_only()
        .join_as(JoinType::InnerJoin, Relation::From.def(), "giver")
        .join_as(JoinType::InnerJoin, Relation::To.def(), "receiver")
        .filter(mine(who, Column::UserId));
    let values = [
        Column::Date.into_expr(),
        "Transferencia".into(),
        Column::Amount.into_expr(),
        of("giver", accounts::Column::Name),
        of("receiver", accounts::Column::Name),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Column::Note.into_expr(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Column::CreatedAt.into_expr(),
    ];
    kind(query, values)
}

fn in_pockets(who: &Who) -> SelectStatement {
    use pocket_movements::{Column, Relation};
    use pockets::Column as Pocket;
    let query = pocket_movements::Entity::find()
        .select_only()
        .join_as(JoinType::LeftJoin, Relation::From.def(), "giver")
        .join_as(JoinType::LeftJoin, Relation::To.def(), "receiver")
        .filter(mine(who, Column::UserId));
    let title = Expr::case(Column::Type.eq("deposit"), "Aporte a cajita")
        .case(Column::Type.eq("withdrawal"), "Retiro de cajita")
        .finally("Traslado entre cajitas");
    let receiver = || of("receiver", Pocket::Name);
    let values = [
        Column::Date.into_expr(),
        title.into(),
        Column::Amount.into_expr(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Func::coalesce([of("giver", Pocket::Name), receiver()]).into(),
        case(
            of("giver", Pocket::Id).is_not_null(),
            receiver(),
            Expr::null(),
        ),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Column::Note.into_expr(),
        Column::CreatedAt.into_expr(),
    ];
    kind(query, values)
}

fn borrowed(who: &Who) -> SelectStatement {
    use debts::{Column, Relation};
    let query = debts::Entity::find()
        .select_only()
        .join(JoinType::LeftJoin, Relation::Account.def())
        .filter(mine(who, Column::UserId));
    let values = [
        Column::Date.into_expr(),
        case(
            Column::Kind.eq("owe"),
            "Préstamo recibido",
            "Préstamo entregado",
        ),
        Column::Amount.into_expr(),
        accounts::Column::Name.into_expr(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Column::Person.into_expr(),
        Column::Note.into_expr(),
        Expr::null(),
        Column::CreatedAt.into_expr(),
    ];
    kind(query, values)
}

fn paid(who: &Who) -> SelectStatement {
    use debt_payments::{Column, Relation};
    let query = debt_payments::Entity::find()
        .select_only()
        .join(JoinType::InnerJoin, Relation::Debt.def())
        .join(JoinType::LeftJoin, Relation::Account.def())
        .filter(mine(who, Column::UserId));
    let values = [
        Column::Date.into_expr(),
        case(
            debts::Column::Kind.eq("owe"),
            "Abono pagado",
            "Abono recibido",
        ),
        Column::Amount.into_expr(),
        accounts::Column::Name.into_expr(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        Expr::null(),
        debts::Column::Person.into_expr(),
        Expr::null(),
        Expr::null(),
        Column::CreatedAt.into_expr(),
    ];
    kind(query, values)
}

/// The places of what is encrypted in `select_everything`.
pub const SEALED: [(usize, Field); 3] = [
    (9, Field::DebtPerson),
    (10, Field::DebtNote),
    (11, Field::PocketNote),
];

/// Everything the user recorded, from the newest, with the columns of `export::TITLES`. What is
/// encrypted goes after them, because it has to be opened before joining it.
pub fn select_everything(who: &Who) -> Statement {
    let others = [between_accounts, in_pockets, borrowed, paid];
    let all = movements(who)
        .unions(others.map(|one| (UnionType::All, one(who))))
        .take();
    build(
        Query::select()
            .columns(EVERYTHING.into_iter().take(12))
            .from_subquery(all, "everything")
            .order_by("date", Order::Desc)
            .order_by("created_at", Order::Desc),
    )
}
