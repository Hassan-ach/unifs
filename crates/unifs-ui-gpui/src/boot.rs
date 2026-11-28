use unifs_protocol::{
    AccountSummary, ErrorDto, ProtocolError, Query, QueryReply, QueryResult, SessionState,
};

use crate::state::{Bus, Failure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootSurface {
    Loading,
    FirstUse,
    InterruptedOnboarding,
    Unlock,
    Workspace,
    Failed(Failure),
}

pub fn decide(session: Option<SessionState>, accounts: Option<&[AccountSummary]>) -> BootSurface {
    match (session, accounts) {
        (None, _) => BootSurface::Loading,
        (Some(SessionState::NoVault), None) => BootSurface::Loading,
        (Some(SessionState::NoVault), Some([])) => BootSurface::FirstUse,
        (Some(SessionState::NoVault), Some(_)) => BootSurface::InterruptedOnboarding,
        (Some(SessionState::Locked), _) => BootSurface::Unlock,
        (Some(SessionState::Unlocked), _) => BootSurface::Workspace,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootData {
    pub session: SessionState,
    pub accounts: Vec<AccountSummary>,
}

#[derive(Default)]
pub struct BootModel {
    session: Option<SessionState>,
    accounts: Option<Vec<AccountSummary>>,
    failure: Option<Failure>,
}

impl BootModel {
    pub fn surface(&self) -> BootSurface {
        if let Some(failure) = &self.failure {
            return BootSurface::Failed(failure.clone());
        }
        decide(self.session, self.accounts.as_deref())
    }

    pub fn begin(&mut self) {
        self.session = None;
        self.accounts = None;
        self.failure = None;
    }

    pub fn set_session(&mut self, session: SessionState) {
        self.session = Some(session);
    }

    pub fn set_accounts(&mut self, accounts: Vec<AccountSummary>) {
        self.accounts = Some(accounts);
    }

    pub fn fail(&mut self, failure: Failure) {
        self.failure = Some(failure);
    }

    pub fn session(&self) -> Option<SessionState> {
        self.session
    }

    pub fn accounts(&self) -> Option<&[AccountSummary]> {
        self.accounts.as_deref()
    }
}

pub async fn load(bus: &Bus) -> Result<BootData, Failure> {
    let session = query(bus, Query::GetSessionState).await?;
    let accounts = query(bus, Query::ListAccounts).await?;
    let session = match session {
        QueryResult::SessionState(report) => report.state,
        _ => return Err(unexpected_reply()),
    };
    let accounts = match accounts {
        QueryResult::Accounts(list) => list.accounts,
        _ => return Err(unexpected_reply()),
    };
    Ok(BootData { session, accounts })
}

fn unexpected_reply() -> Failure {
    Failure::Bus(Box::new(ErrorDto::from_protocol_error(ProtocolError::QueryStreamClosed)))
}

pub async fn query(bus: &Bus, query: Query) -> Result<QueryResult, Failure> {
    let handle = bus.query(query)?;
    let reply = handle.reply_receiver().recv().await.map_err(|_| unexpected_reply())?;
    match reply {
        QueryReply::Ok(result) => Ok(result),
        QueryReply::Failed(error) => Err(Failure::Bus(Box::new(error))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unifs_types::{AccountRole, AccountStatus, ProviderId};

    fn account() -> AccountSummary {
        AccountSummary {
            account_id: unifs_types::AccountId::parse_str("11111111-1111-4111-8111-111111111111")
                .expect("account"),
            provider: ProviderId::Gdrive,
            display_identifier: "person@example.com".to_owned(),
            status: AccountStatus::Active,
            role: AccountRole::Master,
            total_capacity_bytes: Some(1),
            used_capacity_bytes: Some(0),
        }
    }

    #[test]
    fn no_information_is_loading() {
        assert_eq!(decide(None, None), BootSurface::Loading);
        assert_eq!(decide(Some(SessionState::NoVault), None), BootSurface::Loading);
    }

    #[test]
    fn no_vault_without_accounts_is_the_first_use_welcome() {
        assert_eq!(decide(Some(SessionState::NoVault), Some(&[])), BootSurface::FirstUse);
    }

    #[test]
    fn no_vault_with_accounts_is_interrupted_onboarding() {
        assert_eq!(
            decide(Some(SessionState::NoVault), Some(&[account()])),
            BootSurface::InterruptedOnboarding
        );
    }

    #[test]
    fn a_locked_vault_is_the_unlock_gate() {
        assert_eq!(decide(Some(SessionState::Locked), Some(&[])), BootSurface::Unlock);
        assert_eq!(decide(Some(SessionState::Locked), Some(&[account()])), BootSurface::Unlock);
    }

    #[test]
    fn an_unlocked_vault_enters_the_workspace_without_an_event() {
        assert_eq!(decide(Some(SessionState::Unlocked), Some(&[])), BootSurface::Workspace);
        assert_eq!(
            decide(Some(SessionState::Unlocked), Some(&[account()])),
            BootSurface::Workspace
        );
    }

    #[test]
    fn a_boot_failure_wins_over_partial_data() {
        let mut model = BootModel::default();
        model.set_session(SessionState::NoVault);
        model.set_accounts(Vec::new());
        assert_eq!(model.surface(), BootSurface::FirstUse);
        model.fail(Failure::Ui(crate::error::Error::ClockFailed));
        assert!(matches!(model.surface(), BootSurface::Failed(_)));
        model.begin();
        assert_eq!(model.surface(), BootSurface::Loading);
    }
}
