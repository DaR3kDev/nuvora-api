//! What several records have in common, checked in the same way in all of them. The texts are the
//! ones that the forms of the app show.

use serde_json::{Map, Value};
use validator::ValidateRange;

use crate::shared::types::money::MAX_AMOUNT;
use crate::shared::types::percent::is_exact;
use crate::shared::utils::is_day;
use crate::shared::utils::length::is_at_most;
use crate::shared::{Failure, Request};

type Checked<T> = Result<T, Failure>;

fn wrong<T>(message: &'static str) -> Checked<T> {
    Err(Failure::said(400, message))
}

/// The texts for a number that is not whole, too small or too large.
pub struct Whole {
    pub min: i64,
    pub max: i64,
    pub not_whole: &'static str,
    pub small: &'static str,
    pub large: &'static str,
}

/// Whole pesos, more than zero.
const AMOUNT: Whole = Whole {
    min: 1,
    max: MAX_AMOUNT,
    not_whole: "El valor debe ser un número entero.",
    small: "Escribe un valor mayor que cero.",
    large: "El valor es demasiado grande.",
};

pub const NOT_A_DAY: &str = "Escribe la fecha como AAAA-MM-DD, por ejemplo 2026-01-31.";

pub struct Fields(Map<String, Value>);

impl Fields {
    pub fn read(request: &Request) -> Checked<Self> {
        // Requiring JSON makes browsers ask first before writing from another site.
        if !request
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("application/json"))
        {
            return Err(Failure::said(415, "Se esperaba JSON."));
        }
        match serde_json::from_slice(&request.body) {
            Ok(Value::Object(fields)) => Ok(Self(fields)),
            _ => wrong("El JSON no es válido."),
        }
    }

    /// The id the client chose for a new record. Sending the same request twice carries the same
    /// one, so the second finds the record already there instead of repeating the operation.
    pub fn new_id(&self) -> Checked<String> {
        self.uuid("id", "Falta el identificador de la operación.")
    }

    pub fn uuid(&self, key: &str, missing: &'static str) -> Checked<String> {
        match self.0.get(key).and_then(Value::as_str) {
            Some(id) if is_uuid(id) => Ok(id.into()),
            _ => wrong(missing),
        }
    }

    /// Of other forms, each with its own fields.
    pub fn list(&self, key: &str, missing: &'static str) -> Checked<Vec<Self>> {
        let list = self.0.get(key).and_then(Value::as_array);
        list.filter(|list| !list.is_empty())
            .and_then(|list| {
                let forms = list.iter().map(|one| one.as_object().cloned().map(Self));
                forms.collect()
            })
            .ok_or(Failure::said(400, missing))
    }

    pub fn texts(&self, key: &str, missing: &'static str) -> Checked<Vec<String>> {
        let list = self.0.get(key).and_then(Value::as_array);
        list.and_then(|list| {
            list.iter()
                .map(|one| one.as_str().map(Into::into))
                .collect()
        })
        .ok_or(Failure::said(400, missing))
    }

    /// `missing` says what to write.
    pub fn name(&self, key: &str, missing: &'static str, max: u64) -> Checked<String> {
        let name = self
            .0
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            return wrong(missing);
        }
        if !is_at_most(name, max) {
            return Err(Failure::told(
                400,
                format!("El nombre admite máximo {max} caracteres."),
            ));
        }
        Ok(name.into())
    }

    pub fn note(&self) -> Checked<String> {
        self.text("note", 120, "La nota admite máximo 120 caracteres.")
    }

    /// It can be left empty.
    pub fn text(&self, key: &str, max: u64, too_long: &'static str) -> Checked<String> {
        match self.0.get(key).map(Value::as_str) {
            None => Ok(String::new()),
            Some(None) => wrong("Escribe un texto."),
            Some(Some(text)) if !is_at_most(text.trim(), max) => wrong(too_long),
            Some(Some(text)) => Ok(text.trim().into()),
        }
    }

    pub fn amount(&self, key: &str) -> Checked<i64> {
        self.whole(key, &AMOUNT)
    }

    /// As in all that end in `or_none`, it can be empty but has to be there.
    pub fn amount_or_none(&self, key: &str) -> Checked<Option<i64>> {
        self.whole_or_none(key, &AMOUNT)
    }

    pub fn whole_or_none(&self, key: &str, rule: &Whole) -> Checked<Option<i64>> {
        self.unless_null(key, || self.whole(key, rule))
    }

    fn unless_null<T>(&self, key: &str, read: impl FnOnce() -> Checked<T>) -> Checked<Option<T>> {
        if self.0.get(key) == Some(&Value::Null) {
            return Ok(None);
        }
        read().map(Some)
    }

    /// From `min` to 100, with up to two decimals.
    pub fn percent(&self, key: &str, min: i64) -> Checked<f64> {
        let percent = self.0.get(key).and_then(Value::as_f64);
        percent
            .filter(|percent| {
                percent.validate_range(Some(min as f64), Some(100.0), None, None)
                    && is_exact(*percent)
            })
            .ok_or_else(|| {
                let message =
                    format!("Escribe un porcentaje entre {min} y 100, con máximo dos decimales.");
                Failure::told(400, message)
            })
    }

    /// Of something that has to be chosen from a list. `missing` says what to choose.
    pub fn chosen(&self, key: &str, missing: &'static str) -> Checked<String> {
        match self.0.get(key).and_then(Value::as_str) {
            Some(id) if !id.is_empty() => Ok(id.into()),
            _ => wrong(missing),
        }
    }

    pub fn chosen_or_none(&self, key: &str, missing: &'static str) -> Checked<Option<String>> {
        self.unless_null(key, || self.chosen(key, missing))
    }

    /// The same as `chosen`, when older versions of the app do not send it.
    pub fn maybe_text(&self, key: &str, message: &'static str) -> Checked<Option<String>> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => wrong(message),
        }
    }

    pub fn one_of(
        &self,
        key: &str,
        known: &[&'static str],
        message: &'static str,
    ) -> Checked<&'static str> {
        let text = self.0.get(key).and_then(Value::as_str);
        match known.iter().find(|one| Some(**one) == text) {
            Some(one) => Ok(one),
            None => wrong(message),
        }
    }

    pub fn day(
        &self,
        key: &str,
        missing: &'static str,
        not_a_day: &'static str,
    ) -> Checked<String> {
        match self.0.get(key).and_then(Value::as_str) {
            Some(day) if is_day(day) => Ok(day.into()),
            Some(_) => wrong(not_a_day),
            None => wrong(missing),
        }
    }

    pub fn day_or_none(
        &self,
        key: &str,
        missing: &'static str,
        not_a_day: &'static str,
    ) -> Checked<Option<String>> {
        self.unless_null(key, || self.day(key, missing, not_a_day))
    }

    /// Of a movement.
    pub fn date(&self) -> Checked<String> {
        self.day("date", "Escribe la fecha.", NOT_A_DAY)
    }

    pub fn yes_or_no(&self, key: &str) -> Checked<bool> {
        match self.0.get(key) {
            Some(Value::Bool(value)) => Ok(*value),
            _ => wrong("Elige sí o no."),
        }
    }

    pub fn whole(&self, key: &str, rule: &Whole) -> Checked<i64> {
        let value = self.0.get(key);
        // "5.0" is as whole as "5".
        let number = value.and_then(Value::as_i64).or_else(|| {
            let number = value?.as_f64()?;
            (number.fract() == 0.0).then_some(number as i64)
        });
        match number {
            None => wrong(rule.not_whole),
            Some(number) if !number.validate_range(Some(rule.min), None, None, None) => {
                wrong(rule.small)
            }
            Some(number) if !number.validate_range(None, Some(rule.max), None, None) => {
                wrong(rule.large)
            }
            Some(number) => Ok(number),
        }
    }

    /// Older versions of the app do not send some fields: `None` changes nothing, and `Some(None)`
    /// leaves it empty.
    pub fn maybe_whole(&self, key: &str, rule: &Whole) -> Checked<Option<Option<i64>>> {
        match self.0.get(key) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(_) => self.whole(key, rule).map(|number| Some(Some(number))),
        }
    }
}

/// Of any version, as `crypto.randomUUID()` writes them.
fn is_uuid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(place, byte)| match place {
            8 | 13 | 18 | 23 => *byte == b'-',
            14 => (b'1'..=b'8').contains(byte),
            19 => b"89abAB".contains(byte),
            _ => byte.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_a_real_id_is_accepted() {
        assert!(is_uuid("3f2b8c1e-9d4a-4c6b-8e7f-0a1b2c3d4e5f"));
        for wrong in [
            "",
            "3f2b8c1e-9d4a-0c6b-8e7f-0a1b2c3d4e5f",
            "3f2b8c1e-9d4a-4c6b-7e7f-0a1b2c3d4e5f",
            "3f2b8c1e9d4a4c6b8e7f0a1b2c3d4e5f0000",
            "income:3f2b8c1e-9d4a-4c6b-8e7f-0a1b2",
        ] {
            assert!(!is_uuid(wrong), "{wrong}");
        }
    }

    #[test]
    fn an_id_made_here_is_a_real_one() {
        let made = crate::shared::utils::random::uuid().unwrap();
        assert!(is_uuid(&made), "{made}");
    }

    fn with(value: Value) -> Fields {
        Fields(Map::from_iter([("one".to_owned(), value)]))
    }

    #[test]
    fn an_amount_is_whole_and_fits() {
        for (value, expected) in [
            (json!(1), Ok(1)),
            (json!(5.0), Ok(5)),
            (json!(MAX_AMOUNT), Ok(MAX_AMOUNT)),
            (json!(0), Err(AMOUNT.small)),
            (json!(-1), Err(AMOUNT.small)),
            (json!(MAX_AMOUNT + 1), Err(AMOUNT.large)),
            // Larger than any whole number that the server can hold.
            (json!(1e300), Err(AMOUNT.large)),
            (json!(u64::MAX), Err(AMOUNT.large)),
            (json!(5.5), Err(AMOUNT.not_whole)),
            (json!("5"), Err(AMOUNT.not_whole)),
            (Value::Null, Err(AMOUNT.not_whole)),
        ] {
            let amount = with(value.clone()).amount("one");
            let amount = amount.map_err(|error| error.to_string());
            assert_eq!(amount, expected.map_err(Into::into), "{value}");
        }
    }

    #[test]
    fn what_is_not_sent_is_not_the_same_as_empty() {
        let one = |fields: Fields| fields.maybe_whole("one", &AMOUNT).unwrap();
        assert_eq!(one(Fields(Map::new())), None);
        assert_eq!(one(with(Value::Null)), Some(None));
        assert_eq!(one(with(json!(3))), Some(Some(3)));
        // The ones that always have to be there.
        assert!(Fields(Map::new()).amount_or_none("one").is_err());
        assert_eq!(with(Value::Null).amount_or_none("one").unwrap(), None);
    }

    #[test]
    fn a_percentage_has_two_decimals_at_most() {
        let read = |value: Value, min| with(value).percent("one", min).ok();
        for right in [1.0, 0.29 + 1.0, 33.33, 100.0] {
            assert_eq!(read(json!(right), 1), Some(right));
        }
        for wrong in [json!(0), json!(33.333), json!(100.01), json!("50")] {
            assert_eq!(read(wrong.clone(), 1), None, "{wrong}");
        }
        assert_eq!(read(json!(0), 0), Some(0.0));
    }
}
