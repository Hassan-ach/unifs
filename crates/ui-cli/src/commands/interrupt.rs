use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use protocol::CoreHandle;
use types::RequestId;

use crate::backend;

const EXIT_CODE_INTERRUPTED: i32 = 130;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InterruptAction {
    Cancel(RequestId),
    Exit,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PressPolicy {
    active: Option<RequestId>,
    presses: u32,
}

impl PressPolicy {
    pub(crate) fn begin(&mut self, request_id: RequestId) {
        self.active = Some(request_id);
        self.presses = 0;
    }

    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.presses = 0;
    }

    pub(crate) fn press(&mut self) -> InterruptAction {
        let Some(request_id) = self.active else {
            return InterruptAction::Exit;
        };
        self.presses = self.presses.saturating_add(1);
        if self.presses == 1 {
            InterruptAction::Cancel(request_id)
        } else {
            InterruptAction::Exit
        }
    }
}

struct Shared {
    policy: PressPolicy,
    core: Option<CoreHandle>,
}

static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
static WATCHER: OnceLock<()> = OnceLock::new();

fn shared() -> &'static Mutex<Shared> {
    SHARED.get_or_init(|| Mutex::new(Shared { policy: PressPolicy::default(), core: None }))
}

fn lock_shared() -> MutexGuard<'static, Shared> {
    shared().lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct InterruptGuard;

impl InterruptGuard {
    pub(crate) fn install(core: &CoreHandle, request_id: RequestId) -> Self {
        {
            let mut shared = lock_shared();
            shared.policy.begin(request_id);
            shared.core = Some(core.clone());
        }
        start_watcher();
        Self
    }
}

impl Drop for InterruptGuard {
    fn drop(&mut self) {
        let mut shared = lock_shared();
        shared.policy.clear();
        shared.core = None;
    }
}

fn start_watcher() {
    WATCHER.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("unifs-cli-interrupt".to_owned())
            .spawn(watch_for_interrupts);
        if let Err(error) = spawned {
            eprintln!("unifs: could not start the Ctrl+C watcher: {error}");
        }
    });
}

fn watch_for_interrupts() {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("unifs: could not start the Ctrl+C watcher runtime: {error}");
            return;
        }
    };
    runtime.block_on(async {
        loop {
            match tokio::signal::ctrl_c().await {
                Ok(()) => handle_press(),
                Err(error) => {
                    eprintln!("unifs: stopped listening for Ctrl+C: {error}");
                    return;
                }
            }
        }
    });
}

fn handle_press() {
    let (action, core) = {
        let mut shared = lock_shared();
        (shared.policy.press(), shared.core.clone())
    };
    match action {
        InterruptAction::Exit => std::process::exit(EXIT_CODE_INTERRUPTED),
        InterruptAction::Cancel(request_id) => match core {
            Some(core) => cancel(&core, request_id),
            None => {
                eprintln!("unifs: cannot cancel {request_id}: no daemon connection is available");
            }
        },
    }
}

fn cancel(core: &CoreHandle, request_id: RequestId) {
    match backend::submit_cancel_operation(core, request_id) {
        Ok(_) => eprintln!(
            "unifs: cancelling {request_id}: press Ctrl+C again to exit immediately (the daemon continues cleanup)"
        ),
        Err(error) => eprintln!("unifs: could not cancel {request_id}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use types::RequestId;
    use uuid::Uuid;

    use super::{InterruptAction, PressPolicy};

    fn request_id() -> RequestId {
        RequestId::from_uuid(Uuid::new_v4())
    }

    #[test]
    fn pressing_without_an_active_command_exits() {
        let mut policy = PressPolicy::default();
        assert_eq!(policy.press(), InterruptAction::Exit);
    }

    #[test]
    fn the_first_press_cancels_the_active_command() {
        let mut policy = PressPolicy::default();
        let active = request_id();
        policy.begin(active);
        assert_eq!(policy.press(), InterruptAction::Cancel(active));
    }

    #[test]
    fn the_second_press_exits() {
        let mut policy = PressPolicy::default();
        let active = request_id();
        policy.begin(active);
        assert_eq!(policy.press(), InterruptAction::Cancel(active));
        assert_eq!(policy.press(), InterruptAction::Exit);
    }

    #[test]
    fn a_new_command_resets_the_press_counter() {
        let mut policy = PressPolicy::default();
        let first = request_id();
        policy.begin(first);
        assert_eq!(policy.press(), InterruptAction::Cancel(first));
        let second = request_id();
        policy.begin(second);
        assert_eq!(policy.press(), InterruptAction::Cancel(second));
    }

    #[test]
    fn dropping_the_guard_restores_the_exit_policy() {
        let mut policy = PressPolicy::default();
        policy.begin(request_id());
        policy.clear();
        assert_eq!(policy.press(), InterruptAction::Exit);
    }
}
