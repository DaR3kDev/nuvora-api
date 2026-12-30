use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, Order, QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};

use super::domain::{Part, Plan};
use super::month::{Pocketed, Recorded, Spent};
use crate::infrastructure::database::entities::{
    categories, pocket_movements, pockets, salary_parts, salary_plans, transactions,
};
use crate::infrastructure::database::query::{ask, build, insert, or_zero};
use crate::infrastructure::database::transaction::{Who, mine, owner};
use crate::infrastructure::database::{Error, Row, Statement};

/// The plan of the user, and what was recorded between two days.
pub fn select_month(who: &Who, [first, last]: &[String; 2]) -> Vec<Statement> {
    use categories::Column as Category;
    use pocket_movements::Column as Movement;
    use salary_parts::Column as PartColumn;
    use transactions::Column;
    let of_parts = [
        PartColumn::Id,
        PartColumn::Name,
        PartColumn::Percent,
        PartColumn::Kind,
        PartColumn::PocketId,
    ];
    let recorded = |kind| {
        transactions::Entity::find()
            .select_only()
            .filter(Column::Type.eq(kind))
            .filter(Column::Date.between(first, last))
            .filter(mine(who, Column::UserId))
    };
    vec![
        ask(salary_plans::Entity::find()
            .select_only()
            .column(salary_plans::Column::Salary)
            .filter(mine(who, salary_plans::Column::UserId))),
        ask(salary_parts::Entity::find()
            .select_only()
            .columns(of_parts)
            .filter(mine(who, PartColumn::UserId))
            .order_by_asc(PartColumn::Position)),
        ask(categories::Entity::find()
            .select_only()
            .columns([Category::Id, Category::SalaryPart])
            .filter(Category::SalaryPart.is_not_null())
            .filter(mine(who, Category::UserId))),
        ask(recorded("income").expr(or_zero(Column::Amount.sum()))),
        ask(pocket_movements::Entity::find()
            .select_only()
            .columns([Movement::FromPocketId, Movement::ToPocketId])
            .expr(Movement::Amount.sum())
            .filter(Movement::Date.between(first, last))
            .filter(mine(who, Movement::UserId))
            .group_by(Movement::FromPocketId)
            .group_by(Movement::ToPocketId)),
        ask(recorded("expense")
            .columns([Category::Id, Category::Name])
            .expr(Column::Amount.sum())
            .column(Category::SalaryPart)
            .join(JoinType::InnerJoin, transactions::Relation::Category.def())
            .group_by(Category::Id)
            .order_by(Column::Amount.sum(), Order::Desc)),
    ]
}

fn read_part(row: &Row, categories: &[Row]) -> Result<Part, Error> {
    let id = row.text(0)?;
    let mut category_ids = vec![];
    for category in categories {
        if category.text(1)? == id {
            category_ids.push(category.text(0)?.into());
        }
    }
    Ok(Part {
        id: id.into(),
        name: row.text(1)?.into(),
        percent: row.real(2)?,
        kind: row.text(3)?.into(),
        category_ids,
        pocket_id: row.maybe_text(4)?.map(Into::into),
    })
}

/// What `select_month` found.
pub fn read_month(answers: &[Vec<Row>]) -> Result<Recorded, Error> {
    let plan = match answers[0].first() {
        None => None,
        Some(row) => Some(Plan {
            salary: row.maybe_integer(0)?,
            parts: answers[1]
                .iter()
                .map(|row| read_part(row, &answers[2]))
                .collect::<Result<_, _>>()?,
        }),
    };
    let pocketed = answers[4].iter().map(|row| {
        Ok(Pocketed {
            from: row.maybe_text(0)?.map(Into::into),
            to: row.maybe_text(1)?.map(Into::into),
            amount: row.integer(2)?,
        })
    });
    let spent = answers[5].iter().map(|row| {
        Ok(Spent {
            id: row.text(0)?.into(),
            name: row.text(1)?.into(),
            total: row.integer(2)?,
            part: row.maybe_text(3)?.map(Into::into),
        })
    });
    Ok(Recorded {
        plan,
        income: answers[3][0].integer(0)?,
        pocketed: pocketed.collect::<Result<_, Error>>()?,
        spent: spent.collect::<Result<_, Error>>()?,
    })
}

/// The categories and the pockets of a plan that are the user's, and the parts of it that are not.
pub fn select_used(who: &Who, plan: &Plan) -> Vec<Statement> {
    use categories::Column as Category;
    use pockets::Column as Pocket;
    use salary_parts::Column as PartColumn;
    vec![
        ask(categories::Entity::find()
            .select_only()
            .column(Category::Id)
            .filter(Category::Type.eq("expense"))
            .filter(mine(who, Category::UserId))
            .filter(Category::Id.is_in(plan.categories()))),
        ask(pockets::Entity::find()
            .select_only()
            .column(Pocket::Id)
            .filter(mine(who, Pocket::UserId))
            .filter(Pocket::Id.is_in(plan.pockets()))),
        ask(salary_parts::Entity::find()
            .select_only()
            .column(PartColumn::Id)
            .filter(PartColumn::UserId.into_expr().ne(owner(who)))
            .filter(PartColumn::Id.is_in(plan.parts.iter().map(|part| &part.id)))),
    ]
}

fn clear_parts(who: &Who) -> [Statement; 2] {
    use categories::Column as Category;
    [
        ask(categories::Entity::update_many()
            .col_expr(Category::SalaryPart, Expr::null())
            .filter(Category::SalaryPart.is_not_null())
            .filter(mine(who, Category::UserId))),
        ask(salary_parts::Entity::delete_many().filter(mine(who, salary_parts::Column::UserId))),
    ]
}

/// The parts in their order, with the categories that count in each.
fn insert_part(who: &Who, position: usize, part: &Part) -> [Statement; 2] {
    use categories::Column as Category;
    use salary_parts::Column;
    let row = [
        (Column::Id, (&part.id).into()),
        (Column::UserId, owner(who)),
        (Column::Name, (&part.name).into()),
        (Column::Percent, part.percent.into()),
        (Column::Kind, (&part.kind).into()),
        (Column::PocketId, part.pocket_id.clone().into()),
        (Column::Position, (position as i64).into()),
    ];
    [
        build(&insert(row)),
        ask(categories::Entity::update_many()
            .col_expr(Category::SalaryPart, (&part.id).into())
            .filter(mine(who, Category::UserId))
            .filter(Category::Id.is_in(&part.category_ids))),
    ]
}

/// Replaces the whole plan: its parts and which categories count in each.
pub fn replace(who: &Who, plan: &Plan) -> Vec<Statement> {
    use salary_plans::Column;
    let row = [
        (Column::UserId, owner(who)),
        (Column::Salary, plan.salary.into()),
    ];
    let again = OnConflict::column(Column::UserId)
        .update_column(Column::Salary)
        .to_owned();
    let mut statements = vec![build(insert(row).on_conflict(again))];
    statements.extend(clear_parts(who));
    let parts = plan.parts.iter().enumerate();
    statements.extend(parts.flat_map(|(position, part)| insert_part(who, position, part)));
    statements
}

pub fn delete(who: &Who) -> Vec<Statement> {
    let mut statements = clear_parts(who).to_vec();
    statements.push(ask(
        salary_plans::Entity::delete_many().filter(mine(who, salary_plans::Column::UserId))
    ));
    statements
}
