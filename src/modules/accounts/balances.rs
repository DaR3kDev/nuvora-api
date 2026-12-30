//! Every balance is computed from its movements. Nothing stores one, so none can go out of date.

use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, EntityTrait, JoinType, QueryFilter, QuerySelect, RelationTrait};

use crate::infrastructure::database::entities::{
    accounts, debt_payments, debts, pocket_movements, pockets, transactions, transfers,
};
use crate::infrastructure::database::query::{case, or_zero, same, subquery};

/// What adds up when `adds`, and otherwise takes away.
pub fn signed(adds: Expr, amount: Expr) -> Expr {
    case(adds, amount.clone(), amount.mul(-1))
}

/// Use in a query that selects from `accounts`.
pub fn account_balance() -> Expr {
    use accounts::Column::Id;
    let recorded = transactions::Entity::find()
        .select_only()
        .expr(
            signed(
                transactions::Column::Type.eq("income"),
                transactions::Column::Amount.into_expr(),
            )
            .sum(),
        )
        .filter(same(transactions::Column::AccountId, Id));
    let arrives = || same(transfers::Column::ToAccountId, Id);
    let moved = transfers::Entity::find()
        .select_only()
        .expr(signed(arrives(), transfers::Column::Amount.into_expr()).sum())
        .filter(arrives().or(same(transfers::Column::FromAccountId, Id)));
    let borrowed = debts::Entity::find()
        .select_only()
        .expr(
            signed(
                debts::Column::Kind.eq("owe"),
                debts::Column::Amount.into_expr(),
            )
            .sum(),
        )
        .filter(same(debts::Column::AccountId, Id));
    let paid = debt_payments::Entity::find()
        .select_only()
        .expr(
            signed(
                debts::Column::Kind.ne("owe"),
                debt_payments::Column::Amount.into_expr(),
            )
            .sum(),
        )
        .join(JoinType::InnerJoin, debt_payments::Relation::Debt.def())
        .filter(same(debt_payments::Column::AccountId, Id));
    accounts::Column::InitialBalance
        .into_expr()
        .add(or_zero(subquery(recorded)))
        .add(or_zero(subquery(moved)))
        .add(or_zero(subquery(borrowed)))
        .add(or_zero(subquery(paid)))
}

/// Money of the account that its pockets hold. Use in a query that selects from `accounts`.
pub fn account_reserved() -> Expr {
    let enters = || same(pocket_movements::Column::ToPocketId, pockets::Column::Id);
    let leaves = same(pocket_movements::Column::FromPocketId, pockets::Column::Id);
    let mut held = pockets::Entity::find()
        .select_only()
        .expr(signed(enters(), pocket_movements::Column::Amount.into_expr()).sum())
        .filter(same(pockets::Column::AccountId, accounts::Column::Id));
    QuerySelect::query(&mut held).inner_join(pocket_movements::Entity, enters().or(leaves));
    or_zero(subquery(held))
}

/// Use in a query that selects from `pockets`.
pub fn pocket_balance() -> Expr {
    let enters = || same(pocket_movements::Column::ToPocketId, pockets::Column::Id);
    let leaves = same(pocket_movements::Column::FromPocketId, pockets::Column::Id);
    let held = pocket_movements::Entity::find()
        .select_only()
        .expr(signed(enters(), pocket_movements::Column::Amount.into_expr()).sum())
        .filter(enters().or(leaves));
    or_zero(subquery(held))
}
