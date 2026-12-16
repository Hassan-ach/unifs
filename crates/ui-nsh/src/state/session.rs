use nsh_core::prelude::*;

use super::AppState;

impl AppState {
    pub fn clear_session(&self) {
        self.session_report().set(None);
        self.session_error().set(None);
        self.session_loading().set(false);
    }

    pub fn refresh_session(&self) {
        if !self.connection_status().get().is_connected() {
            self.clear_session();
            return;
        }
        let client = self.daemon_client();
        let state = self.clone();
        self.session_loading().set(true);
        self.session_error().set(None);
        spawn(async move {
            match crate::services::protocol_ui::fetch_session_report(&client).await {
                Ok(report) => {
                    state.session_report().set(Some(report));
                    state.session_error().set(None);
                }
                Err(message) => {
                    state.session_report().set(None);
                    state.session_error().set(Some(message));
                }
            }
            state.session_loading().set(false);
        });
    }
}
