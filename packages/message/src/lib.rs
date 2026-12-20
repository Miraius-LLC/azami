//! A transport-independent contract for text handoff and evidence lookup.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{
    borrow::Cow,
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
const LEGACY_FRAME_PREFIX: &str = "[azami-delivery:v1 ";
const COMPACT_FRAME_PREFIX: &str = "[azami-delivery:v2 ";
const REFERENCE_FRAME_PREFIX: &str = "[azami-delivery:v3 ";
const GENERATED_DELIVERY_IDS: [(char, &str, usize); 2] = [
    ('m', "delivery:message:message-write-", 32),
    ('t', "delivery:assign-", 16),
];

fn lowercase_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn legacy_token(token: &str) -> bool {
    token.len() == 64 && lowercase_hex(token)
}

fn compact_token(token: &str) -> bool {
    token.len() == 22
        && URL_SAFE_NO_PAD
            .decode(token)
            .is_ok_and(|bytes| bytes.len() == 16)
}

fn encode_delivery_id(id: &str) -> String {
    for (tag, prefix, bytes) in GENERATED_DELIVERY_IDS {
        if let Some(suffix) = id.strip_prefix(prefix)
            && suffix.len() == bytes * 2
            && lowercase_hex(suffix)
            && let Ok(binary) = hex::decode(suffix)
        {
            return format!("{tag}{}", URL_SAFE_NO_PAD.encode(binary));
        }
    }
    format!("x{id}")
}

fn decode_delivery_id(encoded: &str) -> Option<Cow<'_, str>> {
    if let Some(id) = encoded.strip_prefix('x') {
        return Some(Cow::Borrowed(id));
    }
    for (tag, prefix, bytes) in GENERATED_DELIVERY_IDS {
        if let Some(suffix) = encoded.strip_prefix(tag) {
            if suffix.len() != (bytes * 8).div_ceil(6) {
                return None;
            }
            let binary = URL_SAFE_NO_PAD.decode(suffix).ok()?;
            return (binary.len() == bytes)
                .then(|| Cow::Owned(format!("{prefix}{}", hex::encode(binary))));
        }
    }
    None
}

/// Correlation metadata for a Delivery. A matching frame alone confers no authority.
#[derive(Clone, Eq, PartialEq)]
pub struct DeliveryFrame<'a> {
    delivery_id: Cow<'a, str>,
    correlation_token: &'a str,
}

impl<'a> DeliveryFrame<'a> {
    /// Detect an Azami marker, including an unsupported or malformed version.
    pub fn contains_marker(text: &str) -> bool {
        text.contains(DELIVERY_MARKER_PREFIX)
    }

    /// Check whether a Delivery ID can be represented in the trailer line.
    pub fn is_valid_id(delivery_id: &str) -> bool {
        !delivery_id.trim().is_empty() && !delivery_id.chars().any(char::is_control)
    }

    /// Validate the exact Delivery ID and correlation token supplied by the Worker.
    pub fn new(delivery_id: &'a str, correlation_token: &'a str) -> Option<Self> {
        (Self::is_valid_id(delivery_id)
            && (legacy_token(correlation_token) || compact_token(correlation_token)))
        .then_some(Self {
            delivery_id: Cow::Borrowed(delivery_id),
            correlation_token,
        })
    }

    /// Append a registered random Delivery reference without a separate token.
    pub fn append_reference(text: &str, reference: &str) -> String {
        format!("{text}\n\n{REFERENCE_FRAME_PREFIX}{reference}]")
    }

    /// Read a final standalone reference marker. The caller validates its syntax
    /// and the Server checks the reference against the bound native session.
    pub fn reference(text: &str) -> Option<&str> {
        let (before, line) = text.rsplit_once('\n')?;
        before.strip_suffix('\n')?;
        line.strip_prefix(REFERENCE_FRAME_PREFIX)?.strip_suffix(']')
    }

    pub fn delivery_id(&self) -> &str {
        self.delivery_id.as_ref()
    }

    /// The ASCII token used to compute the binding digest.
    pub fn correlation_token(&self) -> &'a str {
        self.correlation_token
    }

    /// Append one metadata line after a blank separator, preserving the input bytes.
    ///
    /// The returned text contains the correlation token and is only for handoff.
    pub fn append_to(&self, text: &str) -> String {
        if legacy_token(self.correlation_token) {
            format!(
                "{text}\n\n{LEGACY_FRAME_PREFIX}{} {}]",
                self.delivery_id, self.correlation_token
            )
        } else {
            let encoded = encode_delivery_id(self.delivery_id());
            format!(
                "{text}\n\n{COMPACT_FRAME_PREFIX}{encoded} {}]",
                self.correlation_token
            )
        }
    }

    /// Read the final frame only. Tokens embedded in the body are ordinary text.
    pub fn parse(text: &'a str) -> Option<Self> {
        let (before, line) = text.rsplit_once('\n')?;
        before.strip_suffix('\n')?;
        if let Some(reference) = Self::reference(text)
            && reference.len() == 8
            && lowercase_hex(reference)
        {
            return Some(Self {
                delivery_id: Cow::Borrowed(reference),
                correlation_token: reference,
            });
        }
        if let Some(fields) = line.strip_prefix(COMPACT_FRAME_PREFIX) {
            let (encoded, correlation_token) = fields.strip_suffix(']')?.rsplit_once(' ')?;
            let delivery_id = decode_delivery_id(encoded)?;
            return (Self::is_valid_id(&delivery_id) && compact_token(correlation_token))
                .then_some(Self {
                    delivery_id,
                    correlation_token,
                });
        }
        let fields = line.strip_prefix(LEGACY_FRAME_PREFIX)?.strip_suffix(']')?;
        let (delivery_id, correlation_token) = fields.rsplit_once(' ')?;
        legacy_token(correlation_token).then(|| Self::new(delivery_id, correlation_token))?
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

pub mod formation;
