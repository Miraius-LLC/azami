//! Public observations made by the process harness.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::json;

pub struct Signal {
    id: usize,
    name: String,
}

impl Signal {
    pub fn begin(name: impl Into<String>) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let signal = Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            name: name.into(),
        };
        signal.emit("begin", "");
        signal
    }

    pub fn seen(&self, detail: &str) {
        self.emit("seen", detail);
    }

    pub fn missing(&self) {
        self.emit("missing", "");
    }

    pub fn tool_failed(&self, reason: &str) {
        self.emit("tool", reason);
    }

    pub fn product_failed(&self, reason: &str) {
        self.emit("product", reason);
    }

    fn emit(&self, state: &str, detail: &str) {
        static START: OnceLock<Instant> = OnceLock::new();
        let elapsed = START.get_or_init(Instant::now).elapsed().as_millis();
        let utc = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        println!(
            "TRACE {}",
            json!({
                "id": self.id,
                "utc_ms": utc,
                "elapsed_ms": elapsed,
                "signal": self.name,
                "state": state,
                "detail": detail,
            })
        );
    }
}
