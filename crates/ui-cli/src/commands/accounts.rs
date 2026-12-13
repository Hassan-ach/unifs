use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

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
            println!("accounts:");
            for account in &list.accounts {
                println!(
                    "  id={} provider={:?} id={} status={:?} role={:?}",
                    account.account_id,
                    account.provider,
                    account.display_identifier,
                    account.status,
                    account.role,
                );
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
