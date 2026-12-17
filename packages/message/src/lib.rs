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

const DELIVERY_MARKER_PREFIX: &str = "[azami-delivery:";
const DELIVERY_FRAME_PREFIX: &str = "[azami-delivery:v1 ";
const DELIVERY_TOKEN_HEX_LEN: usize = 64;

/// Correlation metadata for a Delivery. A matching frame alone confers no authority.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DeliveryFrame<'a> {
    delivery_id: &'a str,
    correlation_token: &'a str,
}

impl<'a> DeliveryFrame<'a> {
    /// Detect a Delivery marker even when its frame cannot be read or validated.
    pub fn contains_marker(text: &str) -> bool {
        text.contains(DELIVERY_MARKER_PREFIX)
    }

    /// Check whether a Delivery ID can be represented in the trailer line.
    pub fn is_valid_id(delivery_id: &str) -> bool {
        !delivery_id.trim().is_empty() && !delivery_id.chars().any(char::is_control)
    }

    /// Validate the single-line identifier and lowercase hex token supplied by the Worker.
    pub fn new(delivery_id: &'a str, correlation_token: &'a str) -> Option<Self> {
        if !Self::is_valid_id(delivery_id)
            || correlation_token.len() != DELIVERY_TOKEN_HEX_LEN
            || !correlation_token
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }

        Some(Self {
            delivery_id,
            correlation_token,
        })
    }

    pub fn delivery_id(&self) -> &'a str {
        self.delivery_id
    }

    /// The lowercase ASCII token used to compute the binding digest.
    pub fn correlation_token(&self) -> &'a str {
        self.correlation_token
    }

    /// Append one metadata line after a blank separator, preserving the input bytes.
    ///
    /// The returned text contains the correlation token and is only for handoff.
    pub fn append_to(&self, text: &str) -> String {
        format!(
            "{text}\n\n{DELIVERY_FRAME_PREFIX}{} {}]",
            self.delivery_id, self.correlation_token
        )
    }

    /// Read the final frame only. Tokens embedded in the body are ordinary text.
    pub fn parse(text: &'a str) -> Option<Self> {
        let (before, line) = text.rsplit_once('\n')?;
        before.strip_suffix('\n')?;
        let fields = line
            .strip_prefix(DELIVERY_FRAME_PREFIX)?
            .strip_suffix(']')?;
        let (delivery_id, correlation_token) = fields.rsplit_once(' ')?;
        Self::new(delivery_id, correlation_token)
    }
}

impl std::fmt::Debug for DeliveryFrame<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeliveryFrame")
            .field("delivery_id", &self.delivery_id)
            .finish_non_exhaustive()
    }
}
