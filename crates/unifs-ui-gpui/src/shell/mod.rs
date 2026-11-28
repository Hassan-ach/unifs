use std::sync::Arc;

use gpui_kit::component::{
    alert::Alert,
    button::{Button, ButtonVariants as _},
    label::Label,
    spinner::Spinner,
    v_flex, ActiveTheme as _,
};
use gpui_kit::{
    div, Context, IntoElement, ParentElement, Render, SharedString, Styled, Task, Window,
};
use unifs_protocol::CoreHandle;

use crate::boot::{self, BootModel, BootSurface};
use crate::ports::UiPorts;
use crate::state::Bus;

pub struct Workspace {
    bus: Bus,
    ports: UiPorts,
    boot: BootModel,
    tasks: Vec<Task<()>>,
}

impl Workspace {
    pub fn new(
        core: CoreHandle,
        ports: UiPorts,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut workspace = Self {
            bus: Bus::new(core, Arc::clone(ports.identifiers())),
            ports,
            boot: BootModel::default(),
            tasks: Vec::new(),
        };
        workspace.start_boot(cx);
        workspace
    }

    pub fn ports(&self) -> &UiPorts {
        &self.ports
    }

    pub fn surface(&self) -> BootSurface {
        self.boot.surface()
    }

    fn start_boot(&mut self, cx: &mut Context<Self>) {
        self.boot.begin();
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let loaded = boot::load(&bus).await;
            let _ = this.update(cx, |this, cx| {
                this.apply_boot(loaded, cx);
            });
        });
        self.tasks.push(task);
    }

    fn apply_boot(
        &mut self,
        loaded: Result<boot::BootData, crate::state::Failure>,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(data) => {
                self.boot.set_session(data.session);
                self.boot.set_accounts(data.accounts);
            }
            Err(failure) => self.boot.fail(failure),
        }
        cx.notify();
    }

    fn render_loading(&self) -> impl IntoElement {
        centered().child(Spinner::new()).child(Label::new("Loading").id("boot-loading"))
    }

    fn render_first_use(&self) -> impl IntoElement {
        centered()
            .child(Label::new("Welcome to Unifs").id("boot-first-use"))
            .child(
                Label::new("Connect a storage account to create your encrypted vault.")
                    .id("boot-first-use-detail"),
            )
            .child(Button::new("boot-connect").primary().label("Connect account"))
    }

    fn render_interrupted(&self) -> impl IntoElement {
        centered()
            .child(Label::new("Finish setting up your vault").id("boot-interrupted"))
            .child(
                Label::new("A storage account is connected, but no vault is ready yet.")
                    .id("boot-interrupted-detail"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("boot-create").primary().label("Create a new vault"))
                    .child(Button::new("boot-restore").outline().label("Restore existing data")),
            )
    }

    fn render_unlock(&self) -> impl IntoElement {
        centered()
            .child(Label::new("Unlock your vault").id("boot-unlock"))
            .child(Label::new("Enter your password to continue.").id("boot-unlock-detail"))
    }

    fn render_workspace(&self) -> impl IntoElement {
        centered().child(Label::new("Workspace").id("boot-workspace"))
    }

    fn render_failure(
        &self,
        failure: crate::state::Failure,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let message = SharedString::from(failure.message());
        centered().child(Alert::error("boot-error", message)).child(
            Button::new("boot-retry")
                .label("Retry")
                .on_click(cx.listener(|this, _, _, cx| this.start_boot(cx))),
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = self.boot.surface();
        let body: gpui_kit::AnyElement = match surface {
            BootSurface::Loading => self.render_loading().into_any_element(),
            BootSurface::FirstUse => self.render_first_use().into_any_element(),
            BootSurface::InterruptedOnboarding => self.render_interrupted().into_any_element(),
            BootSurface::Unlock => self.render_unlock().into_any_element(),
            BootSurface::Workspace => self.render_workspace().into_any_element(),
            BootSurface::Failed(failure) => self.render_failure(failure, cx).into_any_element(),
        };
        div().size_full().bg(cx.theme().background).text_color(cx.theme().foreground).child(body)
    }
}

fn centered() -> gpui_kit::Div {
    v_flex().size_full().items_center().justify_center().gap_4().p_8()
}

#[cfg(test)]
mod tests;
