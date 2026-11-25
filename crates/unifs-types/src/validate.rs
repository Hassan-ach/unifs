//! Shape validation trait (specs/unifs-types.md §4.4).

use crate::error::Error;

/// Field-range and encoding checks. Does not check referential integrity.
pub trait ValidateShape {
    /// Returns [`Error`] when a field is outside its encoding bounds.
    #[must_use = "shape validation errors must be handled"]
    fn validate_shape(&self) -> Result<(), Error>;
}
