use std::collections::HashMap;
use std::sync::Arc;

mod accounts_view;
mod actions;
mod boot_flow;
mod boot_render;
mod close;
mod commands;
mod dashboard_view;
mod destination;
mod events;
mod file_detail;
mod files_view;
mod mutation;
mod mutations;
mod security_view;
mod settings_view;
mod transfers;

#[cfg(test)]
mod tests;

mod prelude {
    pub(crate) use gpui_kit::component::{
        alert::Alert,
        breadcrumb::{Breadcrumb, BreadcrumbItem},
        button::{Button, ButtonVariants as _},
        clipboard::Clipboard,
        h_flex,
        input::{Input, InputContentType, InputEvent, InputState},
        label::Label,
        radio::Radio,
        sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
        spinner::Spinner,
        status_bar::StatusBar,
        switch::Switch,
        table::{DataTable, TableEvent, TableState},
        v_flex, ActiveTheme as _, Disableable as _, Icon, TitleBar, WindowExt as _,
    };
    pub(crate) use gpui_kit::{
        div, AppContext as _, Context, Focusable as _, InteractiveElement as _, IntoElement,
        ParentElement, Render, SharedString, Styled, Subscription, Task, TestSupportExt as _,
        Window,
    };
    pub(crate) use protocol::{
        Command, CommandKind, CommandResult, CoreHandle, GlobalEvent, Progress, ProtocolError,
        Query, QueryResult, RequestEvent, SecretString,
    };
    pub(crate) use types::{EncryptionMode, RequestId, Timestamp};

    pub(crate) use crate::boot::{self, BootModel, BootSurface};
    pub(crate) use crate::catalog;
    pub(crate) use crate::components::FormField;
    pub(crate) use crate::dashboard::{self, Dashboard};
    pub(crate) use crate::files::{root_id, Files, FilesDelegate};
    pub(crate) use crate::onboarding::{CreateVault, Onboarding};
    pub(crate) use crate::ports::UiPorts;
    pub(crate) use crate::recovery_keys::RecoveryKeys;
    pub(crate) use crate::state::{Bus, Destination, Failure, SyncModel, UiState};
    pub(crate) use crate::unlock::{RecoveryUnlock, Unlock};

    pub(crate) use super::actions::*;
    pub(crate) use super::mutations::{MovePicker, Mutation};
    pub(crate) use super::security_view::Security;
    pub(crate) use super::transfers::{OperationState, UiOperation, UploadSelection};
}

use actions::{bindings, menus};
use destination::Intent;
use prelude::*;

pub struct Workspace {
    bus: Bus,
    ports: UiPorts,
    window_handle: gpui_kit::AnyWindowHandle,
    boot: BootModel,
    onboarding: Onboarding,
    create: Option<CreateVault>,
    recovery: Option<RecoveryKeys>,
    recovery_dialog_open: bool,
    close_warning_open: bool,
    unlock: Unlock,
    recovery_unlock: Option<RecoveryUnlock>,
    ui_state: UiState,
    sync: SyncModel,
    recovery_present: Option<(u8, u8)>,
    dashboard: Dashboard,
    accounts_failure: Option<Failure>,
    accounts_notice: Option<&'static str>,
    connect_request: Option<RequestId>,
    settings_failure: Option<Failure>,
    settings_draft: Option<EncryptionMode>,
    settings_saving: bool,
    session_vault: Option<types::VaultId>,
    session_method: Option<protocol::UnlockMethod>,
    envelope_revision: Option<types::EnvelopeRevision>,
    files: Files,
    files_table: gpui_kit::Entity<TableState<FilesDelegate>>,
    mutation: Option<Mutation>,
    upload: Option<UploadSelection>,
    remove_confirm: Option<accounts_view::RemoveConfirm>,
    move_picker: Option<MovePicker>,
    operations: Vec<UiOperation>,
    security: Security,
    events_closed: bool,
    file_detail: Option<protocol::FileDetail>,
    detail_loading: bool,
    detail_failure: Option<Failure>,
    files_loaded: bool,
    files_generation: u64,
    data_generation: u64,
    remote_operations: Vec<protocol::OperationSummary>,
    activity_failure: Option<Failure>,
    search: gpui_kit::Entity<InputState>,
    focus_handle: gpui_kit::FocusHandle,
    _subscriptions: Vec<Subscription>,
    intents: HashMap<RequestId, Intent>,
    security_requests: HashMap<RequestId, u64>,
    tasks: Vec<Task<()>>,
}

impl Workspace {
    pub(crate) fn new(
        core: CoreHandle,
        ports: UiPorts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let unlock_password = cx.new(|cx| InputState::new(window, cx).placeholder("Password"));
        let unlock = Unlock::new(unlock_password);
        let subscription = {
            let password = unlock.password.clone();
            cx.subscribe_in(&password, window, |this, _, event, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_unlock(cx);
                }
            })
        };
        let files_table =
            cx.new(|cx| TableState::new(FilesDelegate::new(), window, cx).row_selectable(true));
        let files_subscription = cx.subscribe(&files_table, |this, _, event, cx| {
            this.on_table_event(event, cx);
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search files"));
        let search_subscription = {
            let search = search.clone();
            cx.subscribe_in(&search, window, |this, _, event, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_search(cx);
                }
            })
        };
        cx.bind_keys(bindings());
        cx.set_menus(menus());
        let focus_handle = cx.focus_handle();
        let mut workspace = Self {
            bus: Bus::new(core, Arc::clone(ports.identifiers())),
            ports,
            window_handle: window.window_handle(),
            boot: BootModel::default(),
            onboarding: Onboarding::default(),
            create: None,
            recovery: None,
            recovery_dialog_open: false,
            close_warning_open: false,
            unlock,
            recovery_unlock: None,
            ui_state: UiState::new(gpui_kit::component::Theme::global(cx).mode),
            sync: SyncModel::default(),
            recovery_present: None,
            dashboard: Dashboard::default(),
            accounts_failure: None,
            accounts_notice: None,
            connect_request: None,
            settings_failure: None,
            settings_draft: None,
            settings_saving: false,
            session_vault: None,
            session_method: None,
            envelope_revision: None,
            files: Files::default(),
            mutation: None,
            upload: None,
            remove_confirm: None,
            move_picker: None,
            operations: Vec::new(),
            security: Security::default(),
            events_closed: false,
            file_detail: None,
            detail_loading: false,
            detail_failure: None,
            files_table,
            files_loaded: false,
            files_generation: 0,
            data_generation: 0,
            remote_operations: Vec::new(),
            activity_failure: None,
            search,
            focus_handle,
            _subscriptions: vec![subscription, files_subscription, search_subscription],
            intents: HashMap::new(),
            security_requests: HashMap::new(),
            tasks: Vec::new(),
        };
        workspace.start_boot(cx);
        workspace.start_events(cx);
        workspace.focus_workspace(cx);
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.request_close(window, cx)).unwrap_or(true)
        });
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

    pub(crate) fn select(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.ui_state.set_destination(destination);
        if destination == Destination::Drive {
            self.ensure_files(cx);
        }
        cx.notify();
    }

    pub(crate) fn next_data_generation(&mut self) -> u64 {
        self.data_generation = self.data_generation.wrapping_add(1);
        self.data_generation
    }

    pub(crate) fn push_task(&mut self, task: Task<()>) {
        self.tasks.push(task);
        const MAX_TASKS: usize = 64;
        let excess = self.tasks.len().saturating_sub(MAX_TASKS);
        if excess > 0 {
            self.tasks.drain(0..excess);
        }
    }

    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = SidebarMenu::new()
            .child(self.render_nav_item(Destination::Drive, cx))
            .child(self.render_nav_item(Destination::Activity, cx))
            .child(self.render_nav_item(Destination::Accounts, cx))
            .child(self.render_nav_item(Destination::Security, cx))
            .child(self.render_nav_item(Destination::Settings, cx));
        Sidebar::new("nav")
            .header(
                gpui_kit::component::sidebar::SidebarHeader::new()
                    .child(Label::new("Unifs").id("nav-title")),
            )
            .child(menu)
    }

    pub(crate) fn render_nav_item(
        &self,
        destination: Destination,
        cx: &mut Context<Self>,
    ) -> SidebarMenuItem {
        SidebarMenuItem::new(destination.title())
            .icon(Icon::new(destination.icon()))
            .active(self.ui_state.destination() == destination)
            .on_click(cx.listener(move |this, _, _, cx| this.select(destination, cx)))
    }

    pub(crate) fn render_status_bar(&self) -> impl IntoElement {
        let now = self.ports.clock().now().unwrap_or(Timestamp { unix_ms: 0 });
        StatusBar::new().left(Label::new(self.sync.line(now)).id("status-sync")).right(
            Label::new(match self.latest_progress_line() {
                Some(line) => format!("{} running · {line}", self.active_operation_count()),
                None => format!("{} running", self.active_operation_count()),
            })
            .id("status-pending"),
        )
    }

    pub(crate) fn render_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex().items_stretch().size_full().child(self.render_sidebar(cx)).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py_3()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(
                            Label::new(self.ui_state.destination().title()).id("destination-title"),
                        ),
                )
                .child(div().flex_1().min_h_0().child(self.render_destination(cx)))
                .child(self.render_status_bar()),
        )
    }

    pub(crate) fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        TitleBar::new().child(Label::new("Unifs").id("titlebar-title")).on_close_window(
            move |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.request_quit(window, cx));
            },
        )
    }

    pub(crate) fn render_destination(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.ui_state.destination() {
            Destination::Activity => self.render_activity(cx).into_any_element(),
            Destination::Drive => self.render_files(cx),
            Destination::Accounts => self.render_accounts(cx),
            Destination::Security => self.render_security(cx),
            Destination::Settings => self.render_settings(cx),
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = self.boot.surface();
        let workspace_ready = matches!(surface, BootSurface::Workspace)
            && !self.recovery_dialog_open
            && self.move_picker.is_none()
            && self.mutation.is_none();
        let content: gpui_kit::AnyElement = match surface {
            BootSurface::Loading => self.render_loading().into_any_element(),
            BootSurface::FirstUse => self.render_first_use(cx).into_any_element(),
            BootSurface::InterruptedOnboarding => match self.create.as_ref() {
                Some(form) => self.render_create(form, cx).into_any_element(),
                None => self.render_interrupted(cx).into_any_element(),
            },
            BootSurface::Unlock => self.render_unlock(cx).into_any_element(),
            BootSurface::Workspace => self.render_workspace(cx).into_any_element(),
            BootSurface::Failed(failure) => self.render_failure(failure, cx).into_any_element(),
        };
        let content = v_flex()
            .size_full()
            .min_h_0()
            .child(self.render_title_bar(cx))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element();
        let content = if self.events_closed {
            v_flex()
                .size_full()
                .child(
                    h_flex().id("events-closed").test_support().p_2().gap_2().items_center().child(
                        Alert::error(
                            "events-closed-alert",
                            "The app's event stream closed. Restart Unifs to reconnect.",
                        ),
                    ),
                )
                .child(content)
                .into_any_element()
        } else {
            content
        };
        div()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.request_quit(window, cx)))
            .on_action(cx.listener(move |this, _: &ShowActivity, _, cx| {
                if workspace_ready {
                    this.select(Destination::Activity, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowDrive, _, cx| {
                if workspace_ready {
                    this.select(Destination::Drive, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowAccounts, _, cx| {
                if workspace_ready {
                    this.select(Destination::Accounts, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowSecurity, _, cx| {
                if workspace_ready {
                    this.select(Destination::Security, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowSettings, _, cx| {
                if workspace_ready {
                    this.select(Destination::Settings, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &Search, window, cx| {
                if !workspace_ready {
                    return;
                }
                this.select(Destination::Drive, cx);
                let handle = this.search.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }))
            .on_action(cx.listener(move |this, _: &NewFolder, window, cx| {
                if !workspace_ready {
                    return;
                }
                this.select(Destination::Drive, cx);
                this.begin_new_folder(window, cx);
            }))
            .on_action(cx.listener(move |this, _: &RenameSelected, window, cx| {
                if workspace_ready {
                    this.begin_rename(window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &DeleteSelected, window, cx| {
                if workspace_ready {
                    this.delete_selected(window, cx);
                }
            }))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(content)
    }
}

pub(crate) fn centered() -> gpui_kit::Div {
    v_flex().size_full().items_center().justify_center().gap_4().p_8()
}
