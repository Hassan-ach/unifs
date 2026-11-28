use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::{
    alert::Alert,
    button::{Button, ButtonVariants as _},
    label::Label,
    spinner::Spinner,
    v_flex, ActiveTheme as _, Disableable as _,
};
use gpui_kit::{
    div, Context, IntoElement, ParentElement, Render, SharedString, Styled, Task, Window,
};
use unifs_protocol::{Command, CommandResult, CoreHandle, ProtocolError, RequestEvent};
use unifs_types::{ProviderId, RequestId};

use crate::boot::{self, BootModel, BootSurface};
use crate::onboarding::Onboarding;
use crate::ports::UiPorts;
use crate::state::{Bus, Failure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    ConnectAccount,
}

pub struct Workspace {
    bus: Bus,
    ports: UiPorts,
    boot: BootModel,
    onboarding: Onboarding,
    intents: HashMap<RequestId, Intent>,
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
            onboarding: Onboarding::default(),
            intents: HashMap::new(),
            tasks: Vec::new(),
        };
        workspace.start_boot(cx);
        workspace
    }

    pub fn ports(&self) -> &UiPorts {
        &self.ports
    }

    pub fn onboarding_failure(&self) -> Option<&Failure> {
        self.onboarding.failure()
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

    fn connect_account(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.is_connecting() {
            return;
        }
        self.onboarding.begin_connect();
        self.submit(
            Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None },
            Intent::ConnectAccount,
            cx,
        );
        cx.notify();
    }

    fn submit(&mut self, command: Command, intent: Intent, cx: &mut Context<Self>) {
        match self.bus.submit(command) {
            Ok(submission) => {
                let request_id = submission.request_id;
                self.intents.insert(request_id, intent);
                let events = submission.handle.event_receiver().clone();
                let task = cx.spawn(async move |this, cx| {
                    while let Ok(event) = events.recv().await {
                        let terminal = event.is_terminal();
                        let _ = this.update(cx, |this, cx| {
                            this.apply_request_event(request_id, event, cx);
                        });
                        if terminal {
                            break;
                        }
                    }
                });
                self.tasks.push(task);
            }
            Err(failure) => match intent {
                Intent::ConnectAccount => self.onboarding.fail(failure),
            },
        }
    }

    fn apply_request_event(
        &mut self,
        request_id: RequestId,
        event: RequestEvent,
        cx: &mut Context<Self>,
    ) {
        let intent = self.intents.get(&request_id).copied();
        match event {
            RequestEvent::Accepted | RequestEvent::Progress(_) => {}
            RequestEvent::Completed(result) => {
                self.intents.remove(&request_id);
                match (intent, result) {
                    (Some(Intent::ConnectAccount), CommandResult::AccountConnected { .. }) => {
                        self.onboarding.finish();
                        self.start_boot(cx);
                    }
                    (Some(Intent::ConnectAccount), _) => {
                        self.onboarding.finish();
                        self.onboarding.fail(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    _ => {}
                }
            }
            RequestEvent::Failed(error) => {
                self.intents.remove(&request_id);
                if let Some(Intent::ConnectAccount) = intent {
                    self.onboarding.fail(Failure::Bus(Box::new(error)));
                }
            }
        }
        cx.notify();
    }

    fn render_loading(&self) -> impl IntoElement {
        centered().child(Spinner::new()).child(Label::new("Loading").id("boot-loading"))
    }

    fn render_first_use(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connecting = self.onboarding.is_connecting();
        let mut view = centered()
            .child(Label::new("Welcome to Unifs").id("boot-first-use"))
            .child(
                Label::new("Connect a storage account to create your encrypted vault.")
                    .id("boot-first-use-detail"),
            )
            .child(
                Button::new("boot-connect")
                    .primary()
                    .label("Connect account")
                    .loading(connecting)
                    .disabled(connecting)
                    .on_click(cx.listener(|this, _, _, cx| this.connect_account(cx))),
            );
        if let Some(failure) = self.onboarding.failure() {
            view =
                view.child(Alert::error("onboarding-error", SharedString::from(failure.message())));
        }
        view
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
            BootSurface::FirstUse => self.render_first_use(cx).into_any_element(),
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
