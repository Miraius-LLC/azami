//! Rust bindings for the azami wire protocol, generated from `proto/`.
//!
//! The checked-in bindings use buffa messages and Connect RPC clients and
//! services with the Protobuf codec. Ordinary Cargo builds compile these
//! files directly. The regeneration tool uses a bundled `protoc` and
//! includes the Protobuf well-known types it ships with, so regeneration
//! also works without a system compiler.
//!
//! Protocol v1 names and field numbers define the wire contract independently
//! of internal domain vocabulary. The current schema lives under `proto/`.
//!
//! Run `cargo run --locked -p azami-protocol --example regenerate` after
//! editing the schema or updating code generation dependencies. The
//! workspace check compares a fresh generation with the checked-in files.

#[rustfmt::skip]
mod generated;

pub use generated::azami;

pub mod formation_entry;
pub mod owned_session;

/// Maximum time to wait for window handoff before committing a Team closure.
pub const TEAM_CLOSE_NOTICE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

impl azami::v1::CreateAssignmentRequest {
    /// Check that this command can generate an ID for a single-line Delivery frame.
    #[must_use]
    pub fn accepts_command_id(id: &str) -> bool {
        !id.trim().is_empty() && !id.chars().any(char::is_control)
    }
}

/// Derive the Run ID assigned to a V1 StartRun command.
///
/// Callers use this ID to inspect recorded state if the response is lost.
#[must_use]
pub fn start_run_id(command_id: &str) -> String {
    format!("run:{command_id}")
}

/// Validate the Team ID before inserting it into a coordinator guide.
#[must_use]
pub fn valid_coordinator_guide_team_id(id: &str) -> bool {
    id.strip_prefix("run:").is_some_and(|suffix| {
        (1..=64).contains(&suffix.len())
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })
}

/// Capability for short-code enrollment with approval and proof-bound completion.
pub const CODE_ENROLLMENT_CAPABILITY: &str = "auth.code-enrollment";

/// Capability for generation-aware Worker handshakes, subscriptions and receipts.
pub const WORKER_CONNECTION_CAPABILITY: &str = "worker.connection-generation";

/// Capability for exchanging a locally verified binding for a Member credential.
pub const MEMBER_CREDENTIAL_CAPABILITY: &str = "auth.member-credential";

/// Capability for sending ordered observation reports for a Worker generation.
pub const WORKER_OBSERVATIONS_CAPABILITY: &str = "worker.observations";
/// Capability for receiving verified, launch-scoped Worker observations.
pub const WORKER_OWNED_OBSERVATIONS_CAPABILITY: &str = "worker.owned-launch-observations";
/// This Worker can deliver Tasks through a verified owned Codex exchange.
pub const WORKER_OWNED_DELIVERY_CAPABILITY: &str = "worker.owned-task-delivery";
/// This Worker can deliver Messages through a verified owned Codex exchange.
pub const WORKER_OWNED_MESSAGE_CAPABILITY: &str = "worker.owned-message-delivery";

/// This Worker participates in the deployment that retires stock Codex authority.
pub const WORKER_OWNED_CODEX_CAPABILITY: &str = "worker.owned-codex";
/// This Worker only maintains a generation, without observations or Delivery.
pub const WORKER_GENERATION_ONLY_CAPABILITY: &str = "worker.generation-only";

/// The requested binding belongs to an independently launched Codex session.
pub const CODEX_OWNED_LAUNCH_REQUIRED: &str = "codex_owned_launch_required";

/// Worker Handshake is waiting for legacy generations to disconnect.
pub const WORKER_OWNED_CODEX_ACTIVATION_BLOCKED: &str = "worker_owned_codex_activation_blocked";
/// Worker Handshake requires a Worker that supports the active owned Codex cutover.
pub const WORKER_OWNED_CODEX_UPGRADE_REQUIRED: &str = "worker_owned_codex_upgrade_required";
/// Capability for claiming seats from verified foreground conversation use.
pub const WORKER_CONTINUATION_CAPABILITY: &str = "worker.continuation-seat";
pub const WORKER_OBSERVATION_CONTINUITY_CAPABILITY: &str = "worker.observation-continuity";

/// Negotiated support for durable Worker Delivery bindings and Receipts.
pub const WORKER_DELIVERY_RECEIPTS_CAPABILITY: &str = "worker.delivery-receipts";

/// Durable verification of a hook whose session is absent from local observation.
pub const WORKER_LATE_RECEIPTS_CAPABILITY: &str = "worker.late-receipts";

/// Ability to receive verified Assignment offers and report a pre-input deferral.
pub const WORKER_DELIVERY_OFFERS_CAPABILITY: &str = "worker.delivery-offers";
/// Ability to submit a whole Message to a pane and return one direct outcome.
pub const WORKER_DIRECT_DELIVERY_CAPABILITY: &str = "worker.direct-delivery-window-v2";
/// Ability to check a direct reoffer for evidence without submitting its body.
pub const WORKER_DIRECT_RECONCILIATION_CAPABILITY: &str =
    "worker.direct-delivery-read-only-reconciliation";
/// Ability to check unloaded Codex threads on the Worker heartbeat.
pub const WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY: &str = "worker.codex-delivery-checks-v2";
/// A direct Message refusal ends all input attempts under that offer.
pub const WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY: &str = "worker.direct-delivery-final-refusal";
/// The Server can record a Codex Message awaiting pickup without settling its offer.
pub const WORKER_CODEX_AWAITING_PICKUP_CAPABILITY: &str = "worker.codex-awaiting-pickup";
/// Ability to submit a fixed seating notice before a conversation is known.
pub const WORKER_SEATING_NOTICE_CAPABILITY: &str = "worker.seating-notice";
/// Worker and server can consume an expiring, one-time native input admission.
pub const WORKER_DELIVERY_INPUT_CAPABILITY: &str = "worker.delivery-input";
/// A Worker can bind a new token after a fenced offer changes generation.
pub const WORKER_DELIVERY_REOFFER_CAPABILITY: &str = "worker.delivery-reoffer";

/// Capabilities shared by native routes that reserve, bind, and admit input.
pub const WORKER_NATIVE_INPUT_CAPABILITIES: [&str; 4] = [
    WORKER_DELIVERY_OFFERS_CAPABILITY,
    WORKER_DELIVERY_REOFFER_CAPABILITY,
    WORKER_DELIVERY_RECEIPTS_CAPABILITY,
    WORKER_DELIVERY_INPUT_CAPABILITY,
];

/// Derive the stable Command ID for the original owned turn-start Receipt.
#[must_use]
pub fn owned_delivery_receipt_command_id(delivery_id: &str) -> String {
    format!("owned-turn-started:{delivery_id}")
}

/// Capability for pausing and sealing reservations on a retiring generation.
pub const WORKER_RETIREMENT_CAPABILITY: &str = "worker.retirement";
/// Worker and server can report an oversized native payload before input.
pub const WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY: &str = "worker.delivery-payload-size";

/// Capability for reading pane observations and Run seating for the picker.
pub const PICKER_VIEW_CAPABILITY: &str = "formation.picker-view";
/// Fresh Team creation through an enrolled Worker.
pub const ENROLLED_TEAM_CREATE_CAPABILITY: &str = "formation.enrolled-team-create";

/// Atomic Role and seat additions using version 3 seating intents.
pub const ROLE_ADDITION_CAPABILITY: &str = "formation.role-addition";

/// Versions of the canonical add-only seating intent carried as opaque bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum SeatingIntentVersion {
    Legacy = 1,
    ExistingRoles = 2,
    NewRoles = 3,
}

impl SeatingIntentVersion {
    /// Read the established canonical prefix without rewriting the intent bytes.
    #[must_use]
    pub fn from_bytes(intent: &[u8]) -> Option<Self> {
        match intent {
            [b'[', b'1', b',', ..] => Some(Self::Legacy),
            [b'[', b'2', b',', ..] => Some(Self::ExistingRoles),
            [b'[', b'3', b',', ..] => Some(Self::NewRoles),
            _ => None,
        }
    }
}

// Sensitive response header carrying a Member credential issued to a Worker.
pub const MEMBER_CREDENTIAL_HEADER: &str = "azami-member-credential";

/// Sensitive single-use proof binding a credential preparation to its exchange.
pub const MEMBER_PREPARATION_HEADER: &str = "azami-member-preparation";

/// Negotiated support for v1 shared Formation entry.
pub const FORMATION_ENTRY_CAPABILITY: &str = "formation.shared-entry-v1";

/// Exact Member ID selection for private Messages.
pub const EXACT_MESSAGE_RECIPIENT_CAPABILITY: &str = "formation.message-exact-recipient";

/// Sensitive, issuer-local proof for one prepared Formation invocation.
pub const FORMATION_PREPARATION_HEADER: &str = "azami-formation-preparation";

/// Authenticated instance marker for distinguishing rejected proofs after replacement.
pub const FORMATION_ISSUER_HEADER: &str = "azami-formation-issuer";

/// Fixed refusal before command execution when Ledger read access cannot be confirmed.
pub const LEDGER_READER_UNAVAILABLE: &str = "ledger_reader_unavailable";

/// Sensitive, issuer-local credential for the prepared Task wait reader.
pub const FORMATION_REPORT_READER_HEADER: &str = "azami-formation-report-reader";
/// Lifetime in milliseconds of a newly opened report reader.
pub const FORMATION_REPORT_READER_TTL_HEADER: &str = "azami-formation-report-reader-ttl-ms";

/// Fixed Connect error messages for Member verification after binding or proof checks.
pub const MEMBER_OBSERVATION_UNAVAILABLE: &str = "member_observation_unavailable";
pub const MEMBER_OBSERVATION_CHANGED: &str = "member_observation_changed";
pub const MEMBER_PREPARATION_EXPIRED: &str = "member_preparation_expired";

/// Binding-scoped discovery of active Member seats.
pub const MEMBER_IDENTITY_CAPABILITY: &str = "worker.member_identity";

/// Inspect the authenticated Node before replacing its enrollment.
pub const WORKER_ENROLLMENT_INSPECTION_CAPABILITY: &str = "worker.enrollment-inspection";

/// Optional Member evidence in the existing Run status response.
pub const RUN_MEMBER_STATUS_CAPABILITY: &str = "formation.run-member-status";
/// Read-only native readiness checks and linked deferred Delivery successors.
pub const WORKER_DELIVERY_RECOVERY_CAPABILITY: &str = "worker.delivery_recovery";

/// Worker can render a cancellation notice without requesting a Report.
pub const WORKER_CANCELLATION_NOTICE_CAPABILITY: &str = "worker.cancellation-notice";
/// Minimal same-owner active Team directory with context-bound paging.
pub const ACTIVE_TEAM_DIRECTORY_CAPABILITY: &str = "formation.active-team-directory";
