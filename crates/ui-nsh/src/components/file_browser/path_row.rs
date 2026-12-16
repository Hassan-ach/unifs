use nsh_core::prelude::*;

use crate::ui::theme;
use crate::ui::{button as ui_button, ButtonSize, ButtonVariant};

use super::signals::{BrowseFrame, BrowserSignals};

pub fn path_row(browser: BrowserSignals) -> impl IntoElement {
    when(
        move || browser.breadcrumb.get().len() > 1,
        move || {
            view().flex_row().flex_wrap().items_center().gap_1().child(each(
                move || browser.breadcrumb.get(),
                |frame| frame.folder_id,
                {
                    let browser = browser.clone();
                    move |frame: ReadSignal<BrowseFrame>, index| {
                        let browser = browser.clone();
                        let label = frame.get().label.clone();
                        let is_last = {
                            let browser = browser.clone();
                            move || index.get() + 1 == browser.breadcrumb.get().len()
                        };
                        view()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(when(
                                move || index.get() > 0,
                                || text("/").text_sm().text_color(move || theme().muted_foreground),
                            ))
                            .child(when(is_last, {
                                let label = label.clone();
                                move || {
                                    text(label.clone()).text_sm().font_weight(FontWeight::SEMIBOLD)
                                }
                            }))
                            .child(when(move || !is_last(), {
                                let browser = browser.clone();
                                let label = label.clone();
                                move || {
                                    let index = index.get();
                                    ui_button(
                                        ButtonVariant::Secondary,
                                        ButtonSize::Small,
                                        || false,
                                        {
                                            let browser = browser.clone();
                                            move || {
                                                let trail = browser.breadcrumb.get();
                                                let Some(next) =
                                                    trail.get(..=index).map(<[_]>::to_vec)
                                                else {
                                                    return;
                                                };
                                                let Some(target) = next.get(index).cloned() else {
                                                    return;
                                                };
                                                browser.go_to_folder(target.folder_id, next);
                                            }
                                        },
                                        text(label.clone()).text_sm(),
                                    )
                                }
                            }))
                    }
                },
            ))
        },
    )
}
