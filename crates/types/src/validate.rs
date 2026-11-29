use crate::error::Error;

pub trait ValidateShape {
    #[must_use = "shape validation errors must be handled"]
    fn validate_shape(&self) -> Result<(), Error>;
}
