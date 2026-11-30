//! Layout tokens: rem-derived spacing and pane constraints.
//!
//! Geometry that must scale with the root font size lives here. Direct pixels
//! are reserved for physical boundaries and the base rem value.

/// Which shell regions a layout shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutSpec {
    pub title_bar: bool,
    pub sidebar: bool,
    pub status_bar: bool,
}

impl Default for LayoutSpec {
    fn default() -> Self {
        Self { title_bar: true, sidebar: true, status_bar: true }
    }
}

/// Product spacing and pane constraints for the Terrazzo shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutTokens {
    /// Root rem in logical pixels at the current zoom.
    pub rem: f32,
    /// Minimum content column width in rem.
    pub content_min_rem: f32,
    /// Minimum detail column width in rem.
    pub detail_min_rem: f32,
    /// Sidebar collapse width in rem, owned by the kit `Sidebar`.
    pub sidebar_rem: f32,
}

impl Default for LayoutTokens {
    fn default() -> Self {
        Self { rem: 16.0, content_min_rem: 24.0, detail_min_rem: 16.0, sidebar_rem: 14.0 }
    }
}

impl LayoutTokens {
    /// Spacing for a whole number of quarter-rem steps.
    #[must_use]
    pub fn space(&self, quarter_steps: u16) -> f32 {
        self.rem * f32::from(quarter_steps) / 4.0
    }

    #[must_use]
    pub fn content_min(&self) -> f32 {
        self.rem * self.content_min_rem
    }

    #[must_use]
    pub fn detail_min(&self) -> f32 {
        self.rem * self.detail_min_rem
    }

    /// The detail pane may not crowd the content column below its minimum.
    #[must_use]
    pub fn can_show_detail(&self, available: f32) -> bool {
        available >= self.content_min() + self.detail_min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_scales_with_rem() {
        let at_16 = LayoutTokens::default();
        let at_18 = LayoutTokens { rem: 18.0, ..LayoutTokens::default() };
        assert_eq!(at_16.space(4), 16.0);
        assert_eq!(at_18.space(4), 18.0);
        assert_eq!(at_18.space(2), 9.0);
    }

    #[test]
    fn the_default_layout_shows_every_shell_region() {
        let spec = LayoutSpec::default();
        assert!(spec.title_bar);
        assert!(spec.sidebar);
        assert!(spec.status_bar);
    }

    #[test]
    fn the_default_window_sizes_fit_the_shell_at_both_rem_values() {
        for rem in [16.0, 18.0] {
            let tokens = LayoutTokens { rem, ..LayoutTokens::default() };
            assert!(tokens.can_show_detail(1024.0 - tokens.sidebar_rem * rem));
            assert!(tokens.can_show_detail(1280.0 - tokens.sidebar_rem * rem));
        }
    }

    #[test]
    fn pane_minimums_scale_and_gate_detail() {
        let tokens = LayoutTokens::default();
        assert_eq!(tokens.content_min(), 384.0);
        assert_eq!(tokens.detail_min(), 256.0);
        assert!(!tokens.can_show_detail(639.0));
        assert!(tokens.can_show_detail(640.0));
    }
}
