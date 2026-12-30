use std::collections::HashSet;
use std::hash::Hash;

use serde::Serialize;
use thiserror::Error;
use validator::ValidateLength;

use crate::shared::types::percent::{format_percent, sum_percents, to_json};

pub const KINDS: [&str; 2] = ["spend", "save"];
const MAX_PARTS: u64 = 10;

#[derive(Debug, Error, PartialEq)]
pub enum PlanError {
    #[error("Agrega al menos una parte.")]
    Empty,
    #[error("Puedes tener máximo {MAX_PARTS} partes.")]
    TooManyParts,
    #[error("Las partes suman {} %. El máximo es 100 %.", format_percent(*.0))]
    TooMuch(f64),
    #[error("Hay dos partes con el mismo nombre.")]
    SameName,
    #[error("Hay una parte repetida.")]
    SamePart,
    #[error("Una categoría solo puede estar en una parte.")]
    SharedCategory,
    #[error("Una cajita solo puede estar en una parte.")]
    SharedPocket,
    #[error("Una de las categorías ya no existe.")]
    NoCategory,
    #[error("Una de las cajitas ya no existe.")]
    NoPocket,
    #[error("No se pudo guardar esa parte.")]
    PartOfAnother,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "to_json")]
    pub percent: f64,
    /// `spend` is a limit not to go over. `save` is a goal to reach.
    pub kind: String,
    /// Expense categories that count in this part.
    pub category_ids: Vec<String>,
    /// Pocket that counts in a `save` part.
    pub pocket_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    /// Without a fixed one, it shares out the income of each month.
    pub salary: Option<i64>,
    pub parts: Vec<Part>,
}

fn has_repeated<T: Eq + Hash>(mut values: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    values.any(|value| !seen.insert(value))
}

impl Plan {
    /// What the parts get wrong together, although each one is right.
    pub fn check(mut self) -> Result<Self, PlanError> {
        let parts = &mut self.parts;
        if parts.is_empty() {
            return Err(PlanError::Empty);
        }
        if !parts.validate_length(None, Some(MAX_PARTS), None) {
            return Err(PlanError::TooManyParts);
        }
        let total = sum_percents(parts.iter().map(|part| part.percent));
        if total > 100.0 {
            return Err(PlanError::TooMuch(total));
        }
        if has_repeated(parts.iter().map(|part| part.name.to_lowercase())) {
            return Err(PlanError::SameName);
        }
        if has_repeated(parts.iter().map(|part| &part.id)) {
            return Err(PlanError::SamePart);
        }
        if has_repeated(parts.iter().flat_map(|part| &part.category_ids)) {
            return Err(PlanError::SharedCategory);
        }
        if has_repeated(parts.iter().filter_map(|part| part.pocket_id.as_ref())) {
            return Err(PlanError::SharedPocket);
        }
        for part in parts {
            // Only savings count the money of a pocket.
            if part.kind == "spend" {
                part.pocket_id = None;
            }
        }
        Ok(self)
    }

    pub fn categories(&self) -> Vec<&String> {
        let parts = self.parts.iter();
        parts.flat_map(|part| &part.category_ids).collect()
    }

    pub fn pockets(&self) -> Vec<&String> {
        let parts = self.parts.iter();
        parts.filter_map(|part| part.pocket_id.as_ref()).collect()
    }
}
