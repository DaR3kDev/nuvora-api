use thiserror::Error;

#[derive(Debug, Error)]
pub enum BudgetError {
    #[error("Esa categoría de gastos ya no existe.")]
    NotFound,
}
