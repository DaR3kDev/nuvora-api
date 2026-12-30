use serde::Serialize;
use serde_json::Value;

use crate::shared::Failure;

/// A repeated request must carry the same data as the record it already created. Otherwise the user
/// changed the form after a save whose answer got lost, and ignoring that would hide the change.
pub fn check_same(existing: &Value, input: &impl Serialize) -> Result<(), Failure> {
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
