//! The app's `ui` layer: styled controls built on `nsh/base` counterparts.
//! Features import from here, never from `nsh/base` directly, and never pass
//! raw colors or radii to controls.

pub mod account_card;
pub mod breadcrumb;
pub mod button;
pub mod error_banner;
pub mod file_row;
pub mod input;
pub mod password_input;
pub mod page_frame;
pub mod popup_menu;
pub mod section;
pub mod theme;

pub use account_card::{account_card, AccountCardProps};
pub use breadcrumb::BreadcrumbSegment;
pub use button::{button, ButtonSize, ButtonVariant};
pub use error_banner::error_banner;
pub use file_row::{actions_for_entry, file_row, FileRowAction, FileRowProps};
pub use input::input;
pub use section::section;
pub use password_input::{password_input, PasswordInputProps};
