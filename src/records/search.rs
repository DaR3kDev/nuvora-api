use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::db::{Statement, Value};
use crate::http::{Failure, Request};
use crate::rules::is_day;

const KINDS: [&str; 3] = ["expense", "income", "transfer"];

/// The filters as they come in the address, and the text.
pub struct Search {
    words: Vec<String>,
    pub kind: Option<&'static str>,
    from: Option<String>,
    to: Option<String>,
    min: Option<i64>,
    max: Option<i64>,
}

/// Without accents or capitals, so "cafe" finds "Café".
fn fold(text: &str) -> String {
    text.nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect::<String>()
        .to_lowercase()
}

/// The app writes "$ 50.000": the sign and its number are one word.
fn words_of(text: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![];
    for word in fold(text).split_whitespace() {
        match words.last_mut() {
            Some(last)
                if last.ends_with('$') && word.starts_with(|one: char| one.is_ascii_digit()) =>
            {
                last.push_str(word);
            }
            _ => words.push(word.into()),
        }
    }
    words
}

/// One with digits can also be the amount, written with dots or not.
fn amount_of(word: &str) -> Option<i64> {
    let digits = word.replace(['$', '.'], "");
    let is_amount =
        (1..=12).contains(&digits.len()) && digits.bytes().all(|one| one.is_ascii_digit());
    is_amount.then(|| digits.parse().ok()).flatten()
}

/// SQLite only knows the capital letters of English, and no accents.
fn folded_column(text: &str) -> String {
    "áéíóúüñÁÉÍÓÚÜÑ"
        .chars()
        .fold(format!("LOWER({text})"), |inside, letter| {
            format!(
                "REPLACE({inside}, '{letter}', '{}')",
                fold(&letter.to_string())
            )
        })
}

impl Search {
    pub fn read(request: &Request) -> Result<Self, Failure> {
        let text = request.asked("text").unwrap_or_default();
        let text = text.trim();
        if text.encode_utf16().count() > 60 {
            return Err(Failure::said(400, "Busca con menos de 60 caracteres."));
        }
        let kind = match request.asked("kind") {
            None => None,
            Some(kind) => Some(
                *KINDS
                    .iter()
                    .find(|known| **known == kind)
                    .ok_or(Failure::said(400, "Ese tipo de movimiento no existe."))?,
            ),
        };
        let day = |name: &str| match request.asked(name) {
            Some(day) if !is_day(&day) => {
                Err(Failure::said(400, "Escribe la fecha como AAAA-MM-DD."))
            }
            day => Ok(day),
        };
        let amount = |name: &str| match request.asked(name).map(|text| text.trim().parse::<i64>()) {
            None => Ok(None),
            Some(Ok(amount)) if amount >= 0 => Ok(Some(amount)),
            Some(Ok(_)) => Err(Failure::said(400, "Escribe un valor válido.")),
            Some(Err(_)) => Err(Failure::said(400, "Escribe un valor entero.")),
        };
        let search = Self {
            words: words_of(text),
            kind,
            from: day("from")?,
            to: day("to")?,
            min: amount("min")?,
            max: amount("max")?,
        };
        let asks_nothing = text.is_empty()
            && search.kind.is_none()
            && search.from.is_none()
            && search.to.is_none()
            && search.min.is_none()
            && search.max.is_none();
        if asks_nothing {
            return Err(Failure::said(400, "Escribe qué quieres buscar."));
        }
        Ok(search)
    }

    /// Adds its conditions to a statement that already has some. `columns` are the text, the amount
    /// and the date. What was typed always goes apart, as a value.
    pub fn narrow(&self, statement: &mut Statement, [text, amount, date]: [&str; 3]) {
        let folded = folded_column(text);
        for word in &self.words {
            let place = statement.add(word);
            let in_text = format!("INSTR({folded}, {place}) > 0");
            let condition = match amount_of(word) {
                Some(number) => {
                    let place = statement.add(number);
                    format!(" AND ({in_text} OR {amount} = {place})")
                }
                None => format!(" AND {in_text}"),
            };
            statement.append(&condition);
        }
        // A limit of zero is the same as none.
        let limits: [(&str, &str, Option<Value>); 4] = [
            (date, ">=", self.from.as_ref().map(Value::from)),
            (date, "<=", self.to.as_ref().map(Value::from)),
            (
                amount,
                ">=",
                self.min.filter(|min| *min > 0).map(Value::from),
            ),
            (
                amount,
                "<=",
                self.max.filter(|max| *max > 0).map(Value::from),
            ),
        ];
        for (column, sign, limit) in limits {
            if let Some(limit) = limit {
                let place = statement.add(limit);
                statement.append(&format!(" AND {column} {sign} {place}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_can_be_typed_in_many_ways() {
        assert_eq!(words_of(" Café  $ 50.000 "), ["cafe", "$50.000"]);
        assert_eq!(words_of("$ almuerzo"), ["$", "almuerzo"]);
        assert_eq!(amount_of("$50.000"), Some(50_000));
        for word in ["$", "cafe", "50k", "1234567890123"] {
            assert_eq!(amount_of(word), None, "{word}");
        }
    }
}
