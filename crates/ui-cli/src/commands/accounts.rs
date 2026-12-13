use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

fn provider_label(provider: types::ProviderId) -> &'static str {
    match provider {
        types::ProviderId::Local => "local",
        types::ProviderId::Gdrive => "gdrive",
    }
}

fn account_status_label(status: types::AccountStatus) -> &'static str {
    match status {
        types::AccountStatus::Active => "active",
        types::AccountStatus::Disconnected => "disconnected",
    }
}

fn account_role_label(role: types::AccountRole) -> &'static str {
    match role {
        types::AccountRole::Master => "master",
        types::AccountRole::Secondary => "secondary",
        types::AccountRole::Backup => "backup",
    }
}

/// List connected accounts.
pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_accounts(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("accounts query timed out".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Accounts(list) => {
            if list.accounts.is_empty() {
                println!("(no accounts)");
            } else {
                for account in &list.accounts {
                    println!("identifier: {}", account.display_identifier);
                    println!("  provider: {}", provider_label(account.provider));
                    println!("  status: {}", account_status_label(account.status));
                    println!("  role: {}", account_role_label(account.role));
                    println!();
                }
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
