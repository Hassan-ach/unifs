use super::*;
use types::{AccountRole, AccountStatus, ProviderId};

fn account() -> AccountSummary {
    AccountSummary {
        account_id: types::AccountId::parse_str("11111111-1111-4111-8111-111111111111")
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
    assert_eq!(decide(Some(SessionState::Unlocked), Some(&[account()])), BootSurface::Workspace);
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
