//! Shared application components.
//!
//! These wrap kit primitives so the product keeps one owner for display text,
//! rules, registers, empty states, form fields and status tags. Feature rows
//! compose them; they do not restyle kit internals.

mod display_text;
mod empty_state;
mod error_row;
mod form_field;
mod register;
mod section;
mod status_tag;

pub use display_text::DisplayText;
pub use empty_state::EmptyState;
pub use error_row::{kind_label, ErrorRow};
pub use form_field::FormField;
pub use register::{Register, RegisterRow, RowTone};
pub use section::{Rule, SectionHeader};
pub use status_tag::StatusTag;

#[cfg(test)]
mod tests;
