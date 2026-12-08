//! A transport-independent contract for text handoff and evidence lookup.

use std::{
    future::Future,
    pin::Pin,
    time::{Instant, SystemTime},
};

/// An adapter operation that can run on the caller's async executor.
pub type MessageFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Caller-owned keys identifying a handoff at its destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HandoffKey<'a> {
    pub correlation_key: &'a str,
    pub destination: &'a str,
}

/// One bounded handoff of text to an opaque destination.
pub struct HandoffRequest<'a> {
    pub key: HandoffKey<'a>,
    pub text: &'a str,
    pub deadline: Instant,
}

/// Evidence scoped to a handoff rather than the surrounding session state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandoffEvidence {
    pub source: String,
    pub reference: Option<String>,
    pub observed_at: Option<SystemTime>,
}

/// Whether the adapter can establish that it handed off text or sent no input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HandoffOutcome<Confirmation = HandoffEvidence, NonSubmission = HandoffEvidence> {
    Confirmed(Confirmation),
    ProvenNonSubmission(NonSubmission),
    /// Input may have been submitted. Reconcile before attempting more input.
    Uncertain,
}

/// One transport's submission and evidence lookup operations.
///
/// Callers own authorization, retry policy, and the durable record.
pub trait HandoffAdapter: Send + Sync {
    /// Attempt one handoff within the supplied deadline.
    ///
    /// Deadline expiry after possible input leaves the outcome uncertain.
    fn submit<'a>(&'a self, request: HandoffRequest<'a>) -> MessageFuture<'a, HandoffOutcome>;

    /// Inspect evidence for this key without submitting any input.
    ///
    /// Missing evidence cannot establish non-submission.
    fn lookup_evidence<'a>(
        &'a self,
        key: HandoffKey<'a>,
        deadline: Instant,
    ) -> MessageFuture<'a, HandoffOutcome>;
}
