//! What several records have in common, checked in the same way in all of them. The texts are the
//! ones that the forms of the app show.

use serde::Serialize;
use serde_json::{Map, Value};

use crate::http::{Failure, Request};
use crate::rules::is_day;
use crate::rules::money::MAX_AMOUNT;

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
        match self.0.get("id").and_then(Value::as_str) {
            Some(id) if is_uuid(id) => Ok(id.into()),
            _ => wrong("Falta el identificador de la operación."),
        }
    }

    /// `missing` says what to write.
    pub fn name(&self, missing: &'static str, max: usize) -> Checked<String> {
        let name = self
            .0
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            return wrong(missing);
        }
        if name.encode_utf16().count() > max {
            return Err(Failure::told(
                400,
                format!("El nombre admite máximo {max} caracteres."),
            ));
        }
        Ok(name.into())
    }

    pub fn note(&self) -> Checked<String> {
        let Some(note) = self.0.get("note") else {
            return Ok(String::new());
        };
        match note.as_str().map(str::trim) {
            Some(note) if note.encode_utf16().count() <= 120 => Ok(note.into()),
            Some(_) => wrong("La nota admite máximo 120 caracteres."),
            None => wrong("La nota debe ser un texto."),
        }
    }

    pub fn amount(&self) -> Checked<i64> {
        self.whole("amount", &AMOUNT)
    }

    /// Of something that has to be chosen from a list. `missing` says what to choose.
    pub fn chosen(&self, key: &str, missing: &'static str) -> Checked<String> {
        match self.0.get(key).and_then(Value::as_str) {
            Some(id) if !id.is_empty() => Ok(id.into()),
            _ => wrong(missing),
        }
    }

    /// The same, when it can be left empty.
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

    pub fn date(&self) -> Checked<String> {
        match self.0.get("date").and_then(Value::as_str) {
            Some(day) if is_day(day) => Ok(day.into()),
            Some(_) => wrong("Escribe la fecha como AAAA-MM-DD, por ejemplo 2026-01-31."),
            None => wrong("Escribe la fecha."),
        }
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
            Some(number) if number < rule.min => wrong(rule.small),
            Some(number) if number > rule.max => wrong(rule.large),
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

/// A repeated request must carry the same data as the record it already created. Otherwise the user
/// changed the form after a save whose answer got lost, and ignoring that would hide the change.
pub fn check_same(existing: &Value, input: &impl Serialize) -> Checked<()> {
    let input = serde_json::to_value(input).map_err(|error| Failure::Broken(error.to_string()))?;
    let is_same = input.as_object().is_some_and(|fields| {
        fields
            .iter()
            .all(|(key, value)| existing.get(key) == Some(value))
    });
    if is_same {
        Ok(())
    } else {
        Err(Failure::said(
            409,
            "Esto ya se había guardado con otros datos. Revísalo en la lista.",
        ))
    }
}

#[cfg(test)]
mod tests {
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
}
