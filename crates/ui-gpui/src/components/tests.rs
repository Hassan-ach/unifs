use gpui_kit::component::button::Button;
use gpui_kit::component::label::Label;
use gpui_kit::{
    div, point, px, size, test::TestWindowExt as _, AppContext as _, Bounds, Context, IntoElement,
    ParentElement, Render, Styled, TestAppContext, Window, WindowBounds, WindowOptions,
};
use types::ErrorKind;

use super::*;

struct Showcase;

impl Render for Showcase {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(
                SectionHeader::new("Drive")
                    .id("section")
                    .description("Files in the selected folder."),
            )
            .child(DisplayText::new("Unifs").id("display"))
            .child(Rule::hairline().id("hairline"))
            .child(Rule::hairline().strong().id("strong-rule"))
            .child(
                Register::new()
                    .row(RegisterRow::new("Upload").id("row-a").detail("2 files"))
                    .row(RegisterRow::new("Download").id("row-b").tone(RowTone::Warning)),
            )
            .child(
                EmptyState::new("No files", "Upload a file to begin.")
                    .id("empty")
                    .action(Button::new("empty-action").label("Upload")),
            )
            .child(
                FormField::new("Folder name")
                    .id("field")
                    .description("Shown to every device.")
                    .validation("A folder with that name exists.")
                    .child(Label::new("control").id("field-control")),
            )
            .child(StatusTag::new("Encrypted", RowTone::Success).id("tag"))
            .child(
                ErrorRow::new(
                    "app.vault.corrupt",
                    ErrorKind::Integrity,
                    "The vault could not be read.",
                )
                .id("error-row")
                .action(Button::new("error-action").label("Retry")),
            )
    }
}

fn open(cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
    cx.update(gpui_kit::init);
    cx.update(crate::theme::apply);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(900.), px(700.)),
        ))),
        ..Default::default()
    };
    cx.update(|cx| gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Showcase)))
        .map(|(handle, _)| handle)
        .expect("open component window")
}

#[gpui_kit::test]
fn the_showcase_renders_every_shared_primitive(cx: &mut TestAppContext) {
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("section-title").value(), Some("Drive"));
        assert_eq!(
            window.find("section-description").value(),
            Some("Files in the selected folder.")
        );
        assert_eq!(window.find("display").value(), Some("Unifs"));
        assert!(window.try_find("hairline").is_some());
        assert!(window.try_find("strong-rule").is_some());
        assert!(window.try_find("row-a").is_some());
        assert!(window.try_find("row-b").is_some());
        assert!(window.try_find("empty").is_some());
        assert!(window.try_find("empty-action").is_some());
        assert_eq!(window.find("field-label").value(), Some("Folder name"));
        assert_eq!(window.find("field-description").value(), Some("Shown to every device."));
        assert_eq!(
            window.find("field-validation").value(),
            Some("A folder with that name exists.")
        );
        assert!(window.try_find("field-control").is_some());
        assert_eq!(window.find("tag-text").value(), Some("Encrypted"));
        assert_eq!(window.find("error-row-code").value(), Some("Code: app.vault.corrupt"));
        assert_eq!(window.find("error-row-kind").value(), Some("Kind: Integrity"));
        assert_eq!(window.find("error-row-message").value(), Some("The vault could not be read."));
        assert!(window.try_find("error-action").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_status_tag_keeps_text_and_tone_separate(cx: &mut TestAppContext) {
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("tag-text").value(), Some("Encrypted"));
        assert_eq!(window.find("error-row-code").value(), Some("Code: app.vault.corrupt"));
        assert_eq!(window.find("error-row-kind").value(), Some("Kind: Integrity"));
        assert_eq!(window.find("error-row-message").value(), Some("The vault could not be read."));
        assert!(window.try_find("error-action").is_some());
    })
    .expect("window");
}
