//! Root-owned presentation memory.
//!
//! `UiState` records choices the user made about the interface itself: theme
//! mode, layout profile, and later the active destination and return origin.
//! It never holds backend snapshots, and changing it never rewrites a feature
//! state machine.

use gpui_kit::assets::IconName;
use gpui_kit::component::ThemeMode;

use crate::theme::ThemeController;

/// The workspace destination the user is looking at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    Drive,
    #[default]
    Activity,
    Accounts,
    Security,
    Settings,
}

impl Destination {
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Drive => "Drive",
            Self::Activity => "Activity",
            Self::Accounts => "Accounts",
            Self::Security => "Security",
            Self::Settings => "Settings",
        }
    }

    #[must_use]
    pub fn icon(self) -> IconName {
        match self {
            Self::Drive => IconName::FolderClosed,
            Self::Activity => IconName::LayoutDashboard,
            Self::Accounts => IconName::Users,
            Self::Security => IconName::ShieldCheck,
            Self::Settings => IconName::Settings,
        }
    }
}

/// Density profile for the shell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutProfile {
    #[default]
    Comfortable,
    Compact,
}

impl LayoutProfile {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "Comfortable",
            Self::Compact => "Compact",
        }
    }
}

/// Presentation choices owned by the workspace root.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiState {
    theme_mode: ThemeMode,
    layout_profile: LayoutProfile,
    destination: Destination,
}

impl UiState {
    #[must_use]
    pub fn new(theme_mode: ThemeMode) -> Self {
        Self {
            theme_mode,
            layout_profile: LayoutProfile::default(),
            destination: Destination::default(),
        }
    }

    #[must_use]
    pub fn theme_mode(&self) -> ThemeMode {
        self.theme_mode
    }

    #[must_use]
    pub fn layout_profile(&self) -> LayoutProfile {
        self.layout_profile
    }

    #[must_use]
    pub fn destination(&self) -> Destination {
        self.destination
    }

    /// Returns true when the destination changed.
    pub fn set_destination(&mut self, destination: Destination) -> bool {
        if self.destination == destination {
            return false;
        }
        self.destination = destination;
        true
    }

    /// Returns true when the mode changed.
    pub fn set_theme_mode(&mut self, mode: ThemeMode) -> bool {
        if self.theme_mode == mode {
            return false;
        }
        self.theme_mode = mode;
        true
    }

    /// Returns true when the profile changed.
    pub fn set_layout_profile(&mut self, profile: LayoutProfile) -> bool {
        if self.layout_profile == profile {
            return false;
        }
        self.layout_profile = profile;
        true
    }

    /// Apply this state's mode through the theme controller.
    pub fn apply_theme(&self, cx: &mut gpui_kit::App) {
        ThemeController::apply(cx, self.theme_mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_theme_mode_leaves_the_layout_profile_alone() {
        let mut state = UiState::new(ThemeMode::Light);
        assert!(state.set_layout_profile(LayoutProfile::Compact));
        assert!(state.set_theme_mode(ThemeMode::Dark));
        assert_eq!(state.theme_mode(), ThemeMode::Dark);
        assert_eq!(state.layout_profile(), LayoutProfile::Compact);
    }

    #[test]
    fn the_destination_survives_a_theme_and_layout_change() {
        let mut state = UiState::new(ThemeMode::Light);
        assert!(state.set_destination(Destination::Security));
        assert!(state.set_theme_mode(ThemeMode::Dark));
        assert!(state.set_layout_profile(LayoutProfile::Compact));
        assert_eq!(state.destination(), Destination::Security);
    }

    #[test]
    fn setting_the_same_value_reports_no_change() {
        let mut state = UiState::new(ThemeMode::Light);
        assert!(!state.set_theme_mode(ThemeMode::Light));
        assert!(!state.set_layout_profile(LayoutProfile::Comfortable));
    }

    #[gpui_kit::test]
    fn applying_the_state_theme_updates_the_kit_theme(cx: &mut gpui_kit::TestAppContext) {
        let state = UiState::new(ThemeMode::Dark);
        cx.update(|cx| {
            gpui_kit::init(cx);
            state.apply_theme(cx);
        });
        cx.update(|cx| {
            assert_eq!(gpui_kit::component::Theme::global(cx).mode, ThemeMode::Dark);
        });
    }
}
