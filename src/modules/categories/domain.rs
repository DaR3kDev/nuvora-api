use serde::Serialize;
use thiserror::Error;

pub const TYPES: [&str; 2] = ["income", "expense"];

/// They are saved: do not rename them.
const ICONS: &str =
    "home bills cart food transport health clothes pets fun other power water internet phone rent
repairs furniture laundry plants coffee snacks bread drinks sweets car motorbike bike fuel
parking travel hotel beach medicine dentist glasses gym sports beauty baby love friends gift
party donations streaming movies music books photos education tech jewelry subscriptions
shipping work savings cash investments sales bank card taxes insurance fruit meat fish milk
lunch restaurant smoking train boat luggage gas trash building appliances light paint garden
dogs cats doctor vaccine mind perfume shoes watch swimming running basketball art headphones
tickets toys bets supplies languages church christmas legal mail farm wallet coins";

#[derive(Debug, Error, PartialEq)]
pub enum CategoryError {
    #[error("Esa categoría ya no existe.")]
    NotFound,
    #[error("Elige un icono.")]
    UnknownIcon,
    #[error("Esa parte del salario ya no existe.")]
    NoSalaryPart,
    #[error("No puedes cambiar el tipo: la categoría ya tiene movimientos.")]
    TypeInUse,
    #[error("No se puede eliminar: la categoría tiene movimientos.")]
    InUse,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub name: String,
    pub r#type: &'static str,
    pub icon: String,
    /// Part of the salary plan where its expenses count.
    pub salary_part_id: Option<String>,
}

impl Category {
    pub fn check(mut self) -> Result<Self, CategoryError> {
        if !ICONS.split_whitespace().any(|known| known == self.icon) {
            return Err(CategoryError::UnknownIcon);
        }
        // Only expenses use up the salary.
        if self.r#type != "expense" {
            self.salary_part_id = None;
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_expenses_count_in_the_salary() {
        let category = |r#type, icon: &str| Category {
            name: "Una".into(),
            r#type,
            icon: icon.into(),
            salary_part_id: Some("parte".into()),
        };
        let part = |r#type| category(r#type, "cart").check().unwrap().salary_part_id;
        assert_eq!(part("expense").as_deref(), Some("parte"));
        assert_eq!(part("income"), None);
        let wrong = category("expense", "dragon").check().unwrap_err();
        assert_eq!(wrong, CategoryError::UnknownIcon);
    }
}
