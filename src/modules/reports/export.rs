//! A file that Excel opens in Spanish.

/// From left to right, as the columns of the query.
const TITLES: &str =
    "Fecha;Tipo;Valor;Cuenta;Cuenta de destino;Categoría;Cajita;Cajita de destino;Nota";

pub enum Cell<'a> {
    Number(i64),
    Text(&'a str),
    Empty,
}

fn to_text(cell: &Cell) -> String {
    let text = match cell {
        Cell::Number(number) => return number.to_string(),
        Cell::Text(text) => text,
        Cell::Empty => return String::new(),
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

/// One row for each movement.
pub fn to_csv<'a>(rows: impl Iterator<Item = Vec<Cell<'a>>>) -> String {
    // The mark at the start tells Excel that the accents are UTF-8.
    let mut csv = format!("\u{feff}{TITLES}\r\n");
    for row in rows {
        let cells: Vec<_> = row.iter().map(to_text).collect();
        csv += &cells.join(";");
        csv += "\r\n";
    }
    csv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spreadsheet_never_runs_what_a_person_wrote() {
        assert_eq!(to_text(&Cell::Text("=1+1")), "'=1+1");
        assert_eq!(
            to_text(&Cell::Text("Pan; \"queso\"")),
            "\"Pan; \"\"queso\"\"\""
        );
        assert_eq!(to_text(&Cell::Number(-5)), "-5");
    }
}
