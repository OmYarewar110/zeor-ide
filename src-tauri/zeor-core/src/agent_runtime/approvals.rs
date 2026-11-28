use parking_lot::Mutex;
use std::collections::HashMap;
use tokio::sync::oneshot;

#[derive(Default)]
pub struct ApprovalRegistry {
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl ApprovalRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, request_id: String) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(request_id, tx);
        rx
    }

    pub fn resolve(&self, request_id: &str, approved: bool) -> bool {
        if let Some(tx) = self.pending.lock().remove(request_id) {
            let _ = tx.send(approved);
            true
        } else {
            false
        }
    }

    pub fn cancel_all(&self) {
        for (_, tx) in self.pending.lock().drain() {
            let _ = tx.send(false);
        }
    }
}
