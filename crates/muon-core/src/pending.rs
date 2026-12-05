//! Requests waiting on the user (permission prompts, questions), answered
//! from the UI by id.

use std::collections::HashMap;
use std::sync::Mutex;

use tokio::sync::oneshot;

pub struct Pending<T> {
    /// Ids look like `<prefix>_<uuid>`, so they say what they're for.
    prefix: &'static str,
    waiting: Mutex<HashMap<String, oneshot::Sender<T>>>,
}

impl<T> Pending<T> {
    pub fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            waiting: Mutex::new(HashMap::new()),
        }
    }

    pub fn register(&self) -> (String, oneshot::Receiver<T>) {
        let id = format!("{}_{}", self.prefix, uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();
        self.waiting
            .lock()
            .expect("pending lock")
            .insert(id.clone(), tx);
        (id, rx)
    }

    /// Answer a request. False if nothing was waiting for it any more.
    pub fn resolve(&self, id: &str, answer: T) -> bool {
        let sender = self.waiting.lock().expect("pending lock").remove(id);
        sender.is_some_and(|tx| tx.send(answer).is_ok())
    }

    pub fn forget(&self, id: &str) {
        self.waiting.lock().expect("pending lock").remove(id);
    }
}
