use crate::backend;
use protocol::CommandHandle;
use protocol::CoreHandle;
use protocol::RequestEvent;

use super::interrupt::InterruptGuard;

pub(crate) fn finish(
    core: &CoreHandle,
    handle: CommandHandle,
    detach: bool,
    label: &str,
) -> Result<Option<RequestEvent>, String> {
    let request_id = handle.request_id();
    if detach {
        println!("request_id: {request_id}");
        println!(
            "{label} continues in the daemon. Cancel it with: unifs-cli operation cancel {request_id}"
        );
        return Ok(None);
    }
    let _interrupt_guard = InterruptGuard::install(core, request_id);
    match backend::wait_for_command_terminal_until_done(&handle) {
        Some(event) => Ok(Some(event)),
        None => Err(format!(
            "{label} did not finish: the daemon connection was lost (request_id: {request_id}).\n\
             The operation may still be running in the daemon.\n\
             Check it with: unifs-cli operation list\n\
             Cancel it with: unifs-cli operation cancel {request_id}"
        )),
    }
}
