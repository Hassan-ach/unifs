//! Shape validation trait (specs/unifs-types.md §4.4).

use crate::error::Error;

pub trait ValidateShape {
    fn validate_shape(&self) -> Result<(), Error>;
}
