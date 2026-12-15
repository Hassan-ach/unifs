use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::Mutex;

pub struct ConnectionGuard {
    pub(crate) active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    pub(crate) connection_id: uuid::Uuid,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let mut retries = 0;
        loop {
            match self.active_connections.try_lock() {
                Ok(mut active) => {
                    active.remove(&self.connection_id);
                    return;
                }
                Err(_) => {
                    retries += 1;
                    if retries >= 50 {
                        tracing::warn!(
                            connection_id = %self.connection_id,
                            "could not remove connection id from active set under contention"
                        );
                        return;
                    }
                    std::thread::yield_now();
                }
            }
        }
    }
}
