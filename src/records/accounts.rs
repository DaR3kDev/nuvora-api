use serde::Serialize;
use serde_json::{Value, json};

use super::balances::{account_balance, account_reserved};
use super::{all, done, saved};
use crate::caller::{Answer, Caller, Who};
use crate::db::{Database, Row, Statement};
use crate::fields::{Fields, Whole, check_same};
use crate::http::Failure;
use crate::rules::card::{self, Purchase};
use crate::rules::{bogota_day, money::MAX_AMOUNT};
use crate::{mine, owner};

const NOT_FOUND: Failure = Failure::said(404, "Esa cuenta ya no existe.");

const TYPES: [&str; 4] = ["cash", "bank", "savings", "card"];
const INITIAL_BALANCE: Whole = Whole {
    min: -MAX_AMOUNT,
    max: MAX_AMOUNT,
    not_whole: "El saldo inicial debe ser un número entero.",
    small: "El saldo inicial es demasiado grande.",
    large: "El saldo inicial es demasiado grande.",
};
const CREDIT_LIMIT: Whole = Whole {
    min: 1,
    max: MAX_AMOUNT,
    not_whole: "El cupo debe ser un número entero.",
    small: "Escribe un cupo mayor que cero.",
    large: "El cupo es demasiado grande.",
};

const fn day_of_month(message: &'static str) -> Whole {
    Whole {
        min: 1,
        max: 31,
        not_whole: message,
        small: message,
        large: message,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    name: String,
    r#type: &'static str,
    /// Negative when the account starts in debt.
    initial_balance: i64,
    // Only for credit cards. Without them, older versions of the app change nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    credit_limit: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cutoff_day: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payment_day: Option<Option<i64>>,
}

impl Account {
    fn read(fields: &Fields) -> Result<Self, Failure> {
        let mut account = Self {
            name: fields.name("name", "Escribe un nombre para la cuenta.", 40)?,
            r#type: fields.one_of("type", &TYPES, "Elige un tipo de cuenta.")?,
            initial_balance: fields.whole("initialBalance", &INITIAL_BALANCE)?,
            credit_limit: fields.maybe_whole("creditLimit", &CREDIT_LIMIT)?,
            cutoff_day: fields.maybe_whole(
                "cutoffDay",
                &day_of_month("Escribe un día de corte entre 1 y 31."),
            )?,
            payment_day: fields.maybe_whole(
                "paymentDay",
                &day_of_month("Escribe un día de pago entre 1 y 31."),
            )?,
        };
        // One day without the other cannot tell what to pay.
        if account.cutoff_day.flatten().is_some() != account.payment_day.flatten().is_some() {
            return Err(Failure::said(
                400,
                "Escribe los dos días, el de corte y el de pago, o ninguno.",
            ));
        }
        if account.r#type != "card" {
            (
                account.credit_limit,
                account.cutoff_day,
                account.payment_day,
            ) = (Some(None), Some(None), Some(None));
        }
        Ok(account)
    }
}

const NAMES: [&str; 10] = [
    "id",
    "name",
    "type",
    "initialBalance",
    "archived?",
    "creditLimit",
    "cutoffDay",
    "paymentDay",
    "balance",
    "reserved",
];

macro_rules! select {
    () => {
        concat!(
            "SELECT id, name, type, initial_balance, archived, credit_limit, cutoff_day, payment_day, ",
            account_balance!(), ", ", account_reserved!(), " FROM accounts WHERE user_id = ", owner!()
        )
    };
}

fn select_one(who: &Who, id: &str) -> Statement {
    mine!(who, [select!(), " AND id = ?3"], id)
}

fn found(rows: &[Row]) -> Answer {
    Ok(rows.first().ok_or(NOT_FOUND)?.json(&NAMES))
}

pub async fn list<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let query = mine!(caller.who, [select!(), " ORDER BY name COLLATE NOCASE"]);
    Ok(all(&caller.run(vec![query]).await?[0], &NAMES))
}

pub async fn get<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    found(&caller.run(vec![select_one(&caller.who, id)]).await?[0])
}

pub async fn create<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let fields = Fields::read(caller.request)?;
    let id = fields.new_id()?;
    let account = Account::read(&fields)?;
    let insert = mine!(
        caller.who,
        [
            "INSERT INTO accounts (id, user_id, name, type, initial_balance, credit_limit, cutoff_day, payment_day)
             SELECT ?3, user_id, ?4, ?5, ?6, ?7, ?8, ?9
             FROM auth_sessions WHERE token = ?1 AND expires_at > ?2 ON CONFLICT DO NOTHING"
        ],
        &id,
        &account.name,
        account.r#type,
        account.initial_balance,
        account.credit_limit.flatten(),
        account.cutoff_day.flatten(),
        account.payment_day.flatten()
    );
    let answers = caller
        .run(vec![insert, select_one(&caller.who, &id)])
        .await?;
    check_same(&found(&answers[1])?, &account)?;
    saved(&id)
}

pub async fn update<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let account = Account::read(&Fields::read(caller.request)?)?;
    let answers = caller
        .run(vec![
            mine!(
                caller.who,
                [
                    "SELECT 1 FROM pockets WHERE account_id = ?3 AND user_id = ",
                    owner!(),
                    " LIMIT 1"
                ],
                id
            ),
            mine!(
                caller.who,
                [
                    "UPDATE accounts SET name = ?4, type = ?5, initial_balance = ?6,
                       credit_limit = CASE WHEN ?7 = 1 THEN ?8 ELSE credit_limit END,
                       cutoff_day = CASE WHEN ?9 = 1 THEN ?10 ELSE cutoff_day END,
                       payment_day = CASE WHEN ?11 = 1 THEN ?12 ELSE payment_day END
                     WHERE id = ?3 AND user_id = ", owner!(),
                    " AND (?5 <> 'card' OR NOT EXISTS (SELECT 1 FROM pockets WHERE account_id = ?3))
                     RETURNING id"
                ],
                id,
                &account.name,
                account.r#type,
                account.initial_balance,
                i64::from(account.credit_limit.is_some()),
                account.credit_limit.flatten(),
                i64::from(account.cutoff_day.is_some()),
                account.cutoff_day.flatten(),
                i64::from(account.payment_day.is_some()),
                account.payment_day.flatten()
            ),
        ])
        .await?;
    if !answers[1].is_empty() {
        return saved(id);
    }
    Err(if answers[0].is_empty() {
        NOT_FOUND
    } else {
        Failure::said(
            409,
            "Una cuenta con cajitas no puede ser tarjeta de crédito.",
        )
    })
}

/// An archived account must have nothing pending: nobody would see it.
pub async fn set_archived<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    macro_rules! has_pockets {
        () => {
            "EXISTS (SELECT 1 FROM pockets WHERE account_id = accounts.id AND status IN ('active', 'paused'))"
        };
    }
    macro_rules! repeats {
        () => {
            "EXISTS (SELECT 1 FROM recurring_transactions WHERE account_id = accounts.id AND active = 1)"
        };
    }
    let archived = Fields::read(caller.request)?.yes_or_no("archived")?;
    let answers = caller
        .run(vec![
            mine!(
                caller.who,
                [
                    "SELECT ",
                    account_balance!(),
                    ", ",
                    has_pockets!(),
                    ", ",
                    repeats!(),
                    " FROM accounts WHERE id = ?3 AND user_id = ",
                    owner!()
                ],
                id
            ),
            mine!(
                caller.who,
                [
                    "UPDATE accounts SET archived = ?4 WHERE id = ?3 AND user_id = ",
                    owner!(),
                    " AND (?4 = 0 OR (",
                    account_balance!(),
                    " = 0 AND NOT ",
                    has_pockets!(),
                    " AND NOT ",
                    repeats!(),
                    "))"
                ],
                id,
                i64::from(archived)
            ),
        ])
        .await?;
    let account = answers[0].first().ok_or(NOT_FOUND)?;
    if archived {
        let reasons = [
            "Para archivarla debe quedar en $\u{a0}0. Pasa el saldo a otra cuenta.",
            "Primero archiva o completa sus cajitas.",
            "Primero pausa los movimientos que se repiten en ella.",
        ];
        for (place, reason) in reasons.into_iter().enumerate() {
            if account.integer(place)? != 0 {
                return Err(Failure::said(409, reason));
            }
        }
    }
    saved(id)
}

/// What to pay of a credit card, and when.
pub async fn card_status<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let now = caller.who.now;
    let answers = caller
        .run(vec![
            select_one(&caller.who, id),
            // The last cutoff was a month ago at most. Older ones, in one payment, are all billed.
            mine!(
                caller.who,
                [
                    "SELECT date, amount, installments FROM transactions
                     WHERE account_id = ?3 AND user_id = ",
                    owner!(),
                    " AND type = 'expense' AND (installments > 1 OR date >= ?4)"
                ],
                id,
                &bogota_day(now, -62)
            ),
        ])
        .await?;
    let account = found(&answers[0])?;
    let field = |name: &str| account[name].as_i64();
    let status = match (field("cutoffDay"), field("paymentDay"), field("balance")) {
        (Some(cutoff_day), Some(payment_day), Some(balance)) if account["type"] == "card" => {
            let purchases = answers[1]
                .iter()
                .map(|row| {
                    Ok(Purchase {
                        date: row.text(0)?.into(),
                        amount: row.integer(1)?,
                        installments: row.integer(2)?,
                    })
                })
                .collect::<Result<Vec<_>, Failure>>()?;
            card::status(
                cutoff_day,
                payment_day,
                balance,
                &purchases,
                &bogota_day(now, 0),
            )
        }
        _ => None,
    };
    Ok(json!({ "status": status.unwrap_or(Value::Null) }))
}

pub async fn remove<D: Database>(caller: &Caller<'_, D>, id: &str) -> Answer {
    let answers = caller
        .run(vec![
            mine!(
                caller.who,
                [
                    "DELETE FROM accounts WHERE id = ?3 AND user_id = ", owner!(),
                    " AND NOT EXISTS (SELECT 1 FROM transactions WHERE account_id = ?3)
                      AND NOT EXISTS (SELECT 1 FROM pockets WHERE account_id = ?3)
                      AND NOT EXISTS (SELECT 1 FROM debts WHERE account_id = ?3)
                      AND NOT EXISTS (SELECT 1 FROM debt_payments WHERE account_id = ?3)
                      AND NOT EXISTS (SELECT 1 FROM recurring_transactions WHERE account_id = ?3)
                      AND NOT EXISTS (SELECT 1 FROM transfers WHERE from_account_id = ?3 OR to_account_id = ?3)
                     RETURNING id"
                ],
                id
            ),
            select_one(&caller.who, id),
        ])
        .await?;
    if !answers[0].is_empty() {
        return done();
    }
    found(&answers[1])?;
    Err(Failure::said(
        409,
        "No se puede eliminar: la cuenta tiene movimientos, cajitas, deudas o movimientos que se repiten. Puedes archivarla.",
    ))
}
