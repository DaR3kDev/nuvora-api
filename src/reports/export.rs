use serde_json::json;

use crate::caller::{Answer, Caller};
use crate::db::{Database, Row, Value};
use crate::{mine, owner};

/// From left to right, as the columns of the query.
const TITLES: &str =
    "Fecha;Tipo;Valor;Cuenta;Cuenta de destino;Categoría;Cajita;Cajita de destino;Nota";

fn to_cell(value: &Value) -> String {
    let text = match value {
        Value::Integer(number) => return number.to_string(),
        Value::Text(text) => text,
        Value::Null | Value::Real(_) => return String::new(),
    };
    // Spreadsheets would run a text that starts like a formula.
    let guard = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        "'"
    } else {
        ""
    };
    if text.contains(['"', ';', '\r', '\n']) {
        format!("\"{guard}{}\"", text.replace('"', "\"\""))
    } else {
        format!("{guard}{text}")
    }
}

fn to_line(row: &Row) -> String {
    let cells: Vec<String> = row.0.iter().map(to_cell).collect();
    cells.join(";")
}

/// Everything the user recorded, from the newest, as a file that Excel opens in Spanish.
pub async fn get<D: Database>(caller: &Caller<'_, D>) -> Answer {
    let query = mine!(
        caller.who,
        [
            "WITH everything (date, type, amount, account, to_account, category, pocket, to_pocket, note, created_at) AS (
               SELECT t.date, CASE t.type WHEN 'income' THEN 'Ingreso' ELSE 'Gasto' END, t.amount, a.name, NULL,
                 c.name, NULL, NULL, t.note, t.created_at
               FROM transactions t JOIN accounts a ON a.id = t.account_id JOIN categories c ON c.id = t.category_id
               WHERE t.user_id = ", owner!(), "
               UNION ALL
               SELECT t.date, 'Transferencia', t.amount, f.name, o.name, NULL, NULL, NULL, t.note, t.created_at
               FROM transfers t JOIN accounts f ON f.id = t.from_account_id JOIN accounts o ON o.id = t.to_account_id
               WHERE t.user_id = ", owner!(), "
               UNION ALL
               SELECT m.date, CASE m.type WHEN 'deposit' THEN 'Aporte a cajita' WHEN 'withdrawal' THEN 'Retiro de cajita'
                   ELSE 'Traslado entre cajitas' END, m.amount, NULL, NULL, NULL, COALESCE(f.name, o.name),
                 CASE WHEN f.id IS NOT NULL THEN o.name END, m.note, m.created_at
               FROM pocket_movements m LEFT JOIN pockets f ON f.id = m.from_pocket_id
                 LEFT JOIN pockets o ON o.id = m.to_pocket_id
               WHERE m.user_id = ", owner!(), "
               UNION ALL
               SELECT d.date, CASE d.kind WHEN 'owe' THEN 'Préstamo recibido' ELSE 'Préstamo entregado' END, d.amount,
                 a.name, NULL, NULL, NULL, NULL, d.person || CASE d.note WHEN '' THEN '' ELSE ', ' || d.note END,
                 d.created_at
               FROM debts d LEFT JOIN accounts a ON a.id = d.account_id
               WHERE d.user_id = ", owner!(), "
               UNION ALL
               SELECT p.date, CASE d.kind WHEN 'owe' THEN 'Abono pagado' ELSE 'Abono recibido' END, p.amount,
                 a.name, NULL, NULL, NULL, NULL, d.person, p.created_at
               FROM debt_payments p JOIN debts d ON d.id = p.debt_id LEFT JOIN accounts a ON a.id = p.account_id
               WHERE p.user_id = ", owner!(), "
             )
             SELECT date, type, amount, account, to_account, category, pocket, to_pocket, note
             FROM everything ORDER BY date DESC, created_at DESC"
        ]
    );
    let rows = caller.run(vec![query]).await?.remove(0);
    // The mark at the start tells Excel that the accents are UTF-8.
    let mut csv = format!("\u{feff}{TITLES}\r\n");
    for row in &rows {
        csv += &to_line(row);
        csv += "\r\n";
    }
    Ok(json!({ "count": rows.len(), "csv": csv }))
}
