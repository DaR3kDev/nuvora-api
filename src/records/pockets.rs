use serde::Serialize;
use serde_json::Value;

use super::balances::{account_balance, account_reserved, pocket_balance};
use super::{all, done, open_accounts, saved};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, Whole, check_same};
use crate::http::Failure;
use crate::rules::bogota_day;
use crate::rules::money::format_money;
use crate::rules::percent::{format_percent, sum_percents, to_json};
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Esa cajita ya no existe.");

/// The ones that receive money.
fn is_open(status: &str) -> bool {
    matches!(status, "active" | "paused")
}

/// Up to 28 so that every month has the day.
const AUTO_DAY: Whole = Whole {
    min: 1,
    max: 28,
    not_whole: "Escribe un día entre 1 y 28.",
    small: "Escribe un día entre 1 y 28.",
    large: "Escribe un día entre 1 y 28.",
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Pocket {
    name: String,
    description: String,
    /// Fixed once the pocket exists: its money lives in this account.
    account_id: String,
    goal_amount: Option<i64>,
    deadline: Option<String>,
    /// Monthly contribution.
    auto_amount: Option<i64>,
    auto_day: Option<i64>,
    #[serde(serialize_with = "to_json")]
    income_percent: f64,
}

impl Pocket {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        const DEADLINE: &str = "Escribe la fecha como AAAA-MM-DD, por ejemplo 2026-12-31.";
        let pocket = Self {
            name: fields.name("name", "Escribe un nombre para la cajita.", 40)?,
            description: fields.text(
                "description",
                200,
                "La descripción admite máximo 200 caracteres.",
            )?,
            account_id: fields.chosen("accountId", "Elige una cuenta.")?,
            goal_amount: fields.amount_or_none("goalAmount")?,
            deadline: fields.day_or_none("deadline", DEADLINE, DEADLINE)?,
            auto_amount: fields.amount_or_none("autoAmount")?,
            auto_day: fields.whole_or_none("autoDay", &AUTO_DAY)?,
            income_percent: fields.percent("incomePercent", 0)?,
        };
        match (pocket.auto_amount, pocket.auto_day) {
            (Some(_), None) => Err(Failure::said(
                400,
                "Elige qué día del mes se hace el aporte.",
            )),
            (None, Some(_)) => Err(Failure::said(400, "Escribe cuánto se aporta cada mes.")),
            _ => Ok(pocket),
        }
    }
}

const NAMES: [&str; 12] = [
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

macro_rules! select {
    () => {
        concat!(
            "SELECT pockets.id, pockets.name, description, account_id, accounts.name, goal_amount, deadline, status,
               auto_amount, auto_day, income_percent, ",
            pocket_balance!(),
            " FROM pockets JOIN accounts ON accounts.id = pockets.account_id WHERE pockets.user_id = ",
            owner!()
        )
    };
}

pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let query = mine!(
        caller.who,
        [select!(), " ORDER BY pockets.name COLLATE NOCASE"]
    );
    Ok(all(&caller.run(vec![query]).await?[0], &NAMES))
}

pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let query = mine!(caller.who, [select!(), " AND pockets.id = ?3"], id);
    let answers = caller.run(vec![query]).await?;
    Ok(answers[0].first().ok_or(NOT_FOUND)?.json(&NAMES))
}

/// What the other pockets of an account ask for. `account` can be missing: the one of the pocket.
fn select_percents(who: &Who, id: &str, account: Option<&str>) -> Statement {
    mine!(
        who,
        [
            "SELECT income_percent FROM pockets WHERE user_id = ",
            owner!(),
            " AND account_id = COALESCE(?4, (SELECT account_id FROM pockets WHERE id = ?3))
             AND id <> ?3 AND status IN ('active', 'paused')"
        ],
        id,
        account
    )
}

/// The pockets of an account that receive money cannot ask for more than the whole income.
fn check_percent(others: &[Row], percent: f64) -> Result<(), Failure> {
    let others = others
        .iter()
        .map(|row| row.real(0))
        .collect::<Result<Vec<_>, _>>()?;
    let taken = sum_percents(others);
    let free = sum_percents([100.0, -taken]);
    if percent > free {
        let (taken, free) = (format_percent(taken), format_percent(free));
        return Err(Failure::told(
            409,
            format!(
                "Las otras cajitas de esta cuenta ya reparten el {taken} % de los ingresos. Queda {free} %."
            ),
        ));
    }
    Ok(())
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Pocket::read(&fields)?;
    caller
        .change(async |change| {
            let who = change.who;
            let select_saved = mine!(
                who,
                [
                    "SELECT name, description, account_id, goal_amount, deadline, auto_amount, auto_day, income_percent,
                       user_id = ", owner!(), " FROM pockets WHERE id = ?3"
                ],
                &id
            );
            let answers = change
                .read(vec![
                    select_saved,
                    open_accounts::select(who, Some(&input.account_id), None),
                    select_percents(who, &id, Some(&input.account_id)),
                ])
                .await?;
            if let Some(row) = answers[0].first() {
                let existing: Value = row.json(&[
                    "name", "description", "accountId", "goalAmount", "deadline", "autoAmount", "autoDay",
                    "incomePercent", "isTheirs?",
                ]);
                if existing["isTheirs"] == false {
                    return Err(NOT_FOUND);
                }
                return check_same(&existing, &input);
            }
            open_accounts::check(&answers[1], 1, &[])?;
            if answers[1][0].text(3)? == "card" {
                return Err(Failure::said(
                    400,
                    "Una tarjeta de crédito no puede tener cajitas.",
                ));
            }
            check_percent(&answers[2], input.income_percent)?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO pockets (id, user_id, name, description, account_id, goal_amount, deadline, auto_amount,
                       auto_day, income_percent, auto_since)
                     VALUES (?3, ", owner!(), ", ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
                ],
                &id,
                &input.name,
                &input.description,
                &input.account_id,
                input.goal_amount,
                input.deadline.as_ref(),
                input.auto_amount,
                input.auto_day,
                input.income_percent,
                input.auto_amount.map(|_| bogota_day(who.now, 0)).as_ref()
            ));
            Ok(())
        })
        .await?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let input = Pocket::read(&Fields::read(caller.request)?)?;
    caller
        .change(async |change| {
            let who = change.who;
            let select_current = mine!(
                who,
                ["SELECT account_id, status FROM pockets WHERE id = ?3 AND user_id = ", owner!()],
                id
            );
            let answers = change
                .read(vec![select_current, select_percents(who, id, None)])
                .await?;
            let current = answers[0].first().ok_or(NOT_FOUND)?;
            if current.text(0)? != input.account_id {
                return Err(Failure::said(
                    409,
                    "No se puede cambiar la cuenta de una cajita.",
                ));
            }
            if is_open(current.text(1)?) {
                check_percent(&answers[1], input.income_percent)?;
            }
            // With another amount or day, the contributions start again from today.
            change.write(mine!(
                who,
                [
                    "UPDATE pockets SET name = ?4, description = ?5, goal_amount = ?6, deadline = ?7, auto_amount = ?8,
                       auto_day = ?9, income_percent = ?10,
                       auto_since = CASE WHEN auto_amount IS ?8 AND auto_day IS ?9 THEN auto_since ELSE ?11 END
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                &input.name,
                &input.description,
                input.goal_amount,
                input.deadline.as_ref(),
                input.auto_amount,
                input.auto_day,
                input.income_percent,
                input.auto_amount.map(|_| bogota_day(who.now, 0)).as_ref()
            ));
            Ok(())
        })
        .await?;
    saved(id)
}

pub async fn set_status<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let status = Fields::read(caller.request)?.one_of(
        "status",
        &["active", "paused", "completed", "archived"],
        "Elige un estado válido.",
    )?;
    caller
        .change(async |change| {
            let who = change.who;
            let select_current = mine!(
                who,
                [
                    "SELECT status, income_percent, ", pocket_balance!(), " FROM pockets WHERE id = ?3 AND user_id = ",
                    owner!()
                ],
                id
            );
            let select_account = mine!(
                who,
                [
                    "SELECT id, name, archived FROM accounts
                     WHERE id = (SELECT account_id FROM pockets WHERE id = ?3) AND user_id = ", owner!()
                ],
                id
            );
            let answers = change
                .read(vec![
                    select_current,
                    select_account,
                    select_percents(who, id, None),
                ])
                .await?;
            let current = answers[0].first().ok_or(NOT_FOUND)?;
            if current.text(0)? == status {
                return Ok(());
            }
            if status == "archived" && current.integer(2)? != 0 {
                return Err(Failure::said(
                    409,
                    "Retira o traslada el dinero antes de archivar la cajita.",
                ));
            }
            if is_open(status) {
                open_accounts::check(&answers[1], 1, &[])?;
                check_percent(&answers[2], current.real(1)?)?;
            }
            // Months spent paused, completed or archived are not charged when it becomes active again.
            change.write(mine!(
                who,
                [
                    "UPDATE pockets SET status = ?4, auto_since =
                       CASE WHEN ?4 = 'active' AND auto_amount IS NOT NULL THEN ?5 ELSE auto_since END
                     WHERE id = ?3 AND user_id = ", owner!()
                ],
                id,
                status,
                &bogota_day(who.now, 0)
            ));
            Ok(())
        })
        .await?;
    saved(id)
}

/// One that has held money keeps its history: it can only be archived.
pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    macro_rules! is_unused {
        () => {
            " AND NOT EXISTS (SELECT 1 FROM pocket_movements WHERE from_pocket_id = ?3 OR to_pocket_id = ?3)"
        };
    }
    let who = &caller.who;
    let answers = caller
        .run(vec![
            mine!(
                who,
                [
                    "UPDATE salary_parts SET pocket_id = NULL WHERE pocket_id = ?3 AND user_id = ",
                    owner!(),
                    is_unused!()
                ],
                id
            ),
            mine!(
                who,
                [
                    "DELETE FROM pockets WHERE id = ?3 AND user_id = ",
                    owner!(),
                    is_unused!(),
                    " RETURNING id"
                ],
                id
            ),
            select_exists(who, id),
        ])
        .await?;
    if !answers[1].is_empty() {
        return done();
    }
    if answers[2].is_empty() {
        return Err(NOT_FOUND);
    }
    Err(Failure::said(
        409,
        "No se puede eliminar: la cajita tiene historial. Archívala.",
    ))
}

fn select_exists(who: &Who, id: &str) -> Statement {
    mine!(
        who,
        [
            "SELECT 1 FROM pockets WHERE id = ?3 AND user_id = ",
            owner!()
        ],
        id
    )
}

/// Everything that went in or out of a pocket, from the newest.
pub async fn movements<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let who = &caller.who;
    let answers = caller
        .run(vec![
            select_exists(who, id),
            mine!(
                who,
                [
                    "SELECT m.id, m.type, m.origin, m.amount, m.from_pocket_id, m.to_pocket_id, f.name, t.name, m.note, m.date
                     FROM pocket_movements m LEFT JOIN pockets f ON f.id = m.from_pocket_id
                     LEFT JOIN pockets t ON t.id = m.to_pocket_id
                     WHERE m.user_id = ", owner!(), " AND (m.from_pocket_id = ?3 OR m.to_pocket_id = ?3)
                     ORDER BY m.date DESC, m.created_at DESC, m.rowid DESC"
                ],
                id
            ),
        ])
        .await?;
    if answers[0].is_empty() {
        return Err(NOT_FOUND);
    }
    let names = [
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
    Ok(all(&answers[1], &names))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Movement {
    r#type: &'static str,
    from_pocket_id: Option<String>,
    to_pocket_id: Option<String>,
    amount: i64,
    note: String,
}

impl Movement {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let r#type = fields.one_of(
            "type",
            &["deposit", "withdrawal", "transfer"],
            "Elige si aportas, retiras o trasladas.",
        )?;
        let pocket = |key: &str, is_used: bool| {
            is_used
                .then(|| fields.chosen(key, "Elige una cajita."))
                .transpose()
        };
        Ok(Self {
            r#type,
            from_pocket_id: pocket("fromPocketId", r#type != "deposit")?,
            to_pocket_id: pocket("toPocketId", r#type != "withdrawal")?,
            amount: fields.amount("amount")?,
            note: fields.note()?,
        })
    }

    fn check(&self, from: Option<&Row>, to: Option<&Row>) -> Result<(), Failure> {
        if let Some(to) = to
            && !is_open(to.text(1)?)
        {
            let name = to.text(0)?;
            return Err(Failure::told(
                409,
                format!("Reactiva «{name}» para agregarle dinero."),
            ));
        }
        if let Some(from) = from
            && self.amount > from.integer(3)?
        {
            let (name, balance) = (from.text(0)?, format_money(from.integer(3)?));
            return Err(Failure::told(
                409,
                format!("«{name}» solo tiene {balance}."),
            ));
        }
        match (from, to) {
            (Some(_), Some(_)) if self.from_pocket_id == self.to_pocket_id => {
                Err(Failure::said(400, "Elige dos cajitas distintas."))
            }
            (Some(from), Some(to)) if from.text(2)? != to.text(2)? => Err(Failure::said(
                409,
                "Solo puedes trasladar entre cajitas de la misma cuenta.",
            )),
            (None, Some(to)) if self.amount > to.integer(4)? => {
                let available = format_money(to.integer(4)?.max(0));
                Err(Failure::told(
                    409,
                    format!("La cuenta solo tiene {available} disponibles."),
                ))
            }
            _ => Ok(()),
        }
    }
}

/// A pocket, with what it has and what its account has available.
fn select_money(who: &Who, id: Option<&String>) -> Statement {
    mine!(
        who,
        [
            "SELECT pockets.name, status, account_id, ",
            pocket_balance!(),
            ", ",
            account_balance!(),
            " - ",
            account_reserved!(),
            " FROM pockets JOIN accounts ON accounts.id = pockets.account_id
             WHERE pockets.id = ?3 AND pockets.user_id = ",
            owner!()
        ],
        id
    )
}

/// Contributes, withdraws or transfers.
pub async fn move_money<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let input = Movement::read(&fields)?;
    let (from, to) = (input.from_pocket_id.as_ref(), input.to_pocket_id.as_ref());
    caller
        .change(async |change| {
            let who = change.who;
            let select_saved = mine!(
                who,
                [
                    "SELECT type, from_pocket_id, to_pocket_id, amount, note, user_id = ", owner!(),
                    " FROM pocket_movements WHERE id = ?3"
                ],
                &id
            );
            let answers = change
                .read(vec![
                    select_saved,
                    select_money(who, from),
                    select_money(who, to),
                ])
                .await?;
            if let Some(row) = answers[0].first() {
                let existing = row.json(&[
                    "type", "fromPocketId", "toPocketId", "amount", "note", "isTheirs?",
                ]);
                if existing["isTheirs"] == false {
                    return Err(NOT_FOUND);
                }
                return check_same(&existing, &input);
            }
            let (from_row, to_row) = (answers[1].first(), answers[2].first());
            if from.is_some() != from_row.is_some() || to.is_some() != to_row.is_some() {
                return Err(NOT_FOUND);
            }
            input.check(from_row, to_row)?;
            change.write(mine!(
                who,
                [
                    "INSERT INTO pocket_movements (id, user_id, type, origin, amount, from_pocket_id, to_pocket_id, note, date)
                     VALUES (?3, ", owner!(), ", ?4, 'manual', ?5, ?6, ?7, ?8, ?9)"
                ],
                &id,
                input.r#type,
                input.amount,
                from,
                to,
                &input.note,
                &bogota_day(who.now, 0)
            ));
            Ok(())
        })
        .await?;
    saved(&id)
}
