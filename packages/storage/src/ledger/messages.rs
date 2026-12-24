//! Private correspondence stored under the existing ledger writer fence.

use azami_formation::message::{MessageBodyError, MessageEndpoint, MessagePlacement, MessageRoute};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sqlx::FromRow;
use thiserror::Error;

use super::message_notices;
pub use super::message_notices::{DeliveryIssue, LEGACY_EXPIRED_WAITING, MessageNotice};
use super::{
    LedgerActor, LedgerConnection, LedgerError, LedgerTransaction, LedgerWriteTx, NewLedgerEvent,
    Run, RunEvent, RunId, RunTransition, SCHEMA_VERSION, Storage, append, database_time_ms,
    enrolled_seats::{
        CurrentSeat, current_message_member_seat, current_message_seats_at, current_team_seats,
    },
    member_entry::placement_event_id,
    read_run_events_through, record_command_range, recorded_range, require_active,
    transaction_time_ms, write_secrets,
};
use azami_formation::{MemberId, SeatBinding, SeatingActor, TeamName};
pub use direct::{
    CODEX_HOLD_EXPIRED, CODEX_QUEUED, DELIVERY_BODY_EXPIRED, DirectMessageOutcome,
    NON_DELIVERY_PREFIX, WindowNoticeStatus, WindowTaskNoticeRenderer, is_closing_notice,
};

const PREPARE_MS: i64 = 120_000;
const BODY_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const CLEANUP_BATCH: i64 = 128;
pub(super) const EVENT_KIND: &str = "message_recorded";

macro_rules! query {
    ($tx:expr, |$conn:ident| $query:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($conn) => $query.await,
            LedgerConnection::Postgres($conn) => $query.await,
        }
        .map_err(|_| MessageError::Storage)
    };
}

macro_rules! execute {
    ($tx:expr, |$conn:ident| $query:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($conn) => $query.await.map(|result| result.rows_affected()),
            LedgerConnection::Postgres($conn) => $query.await.map(|result| result.rows_affected()),
        }
        .map_err(|_| MessageError::Storage)
    };
}

mod announcements;
pub(super) mod direct;
mod sent;
pub use sent::SentMessagePage;
#[cfg(test)]
pub(crate) mod tests;
pub use announcements::{
    AnnouncementAudience, AnnouncementReceipt, AnnouncementRecipient, AnnouncementScope,
};
pub use direct::{
    DirectDeliveryDecodeError, DirectDeliveryNotice, DirectMessage, DirectWindowKind,
    MalformedDirectDelivery, WaitingDirectMessages,
};

/// Private correspondence failures. None includes submitted text or credentials.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MessageError {
    #[error("the Message body is not UTF-8")]
    Encoding,
    #[error(transparent)]
    Body(#[from] MessageBodyError),
    #[error("the Message body contains a recognized credential")]
    Secret,
    #[error("the original Member seat could not be verified")]
    Source,
    #[error("the Worker observation is temporarily unavailable")]
    ObservationUnavailable,
    #[error("the destination is unavailable")]
    DestinationUnavailable,
    #[error("only a coordinator can message another Team")]
    CrossTeamCoordinatorRequired,
    #[error("the verified destination has changed")]
    DestinationChanged,
    #[error("the announcement has too many active Teams or eligible coordinators")]
    AudienceLimit,
    #[error("there are no eligible coordinator recipients")]
    EmptyAudience(Vec<String>),
    #[error("the announcement preparation expired and was closed")]
    AnnouncementExpired,
    #[error("the announcement receipt cannot fit the transport response")]
    AnnouncementResponseTooLarge,
    #[error("the Message command conflicts with the original intent")]
    Conflict,
    #[error("the Message outcome could not be verified")]
    OutcomeUnavailable,
    #[error("the Message was not recorded")]
    NotRecorded,
    #[error("the Message could not be found")]
    NotFound,
    #[error("the abbreviated Message must be selected by full ID")]
    FullIdRequired,
    #[error("the Message body is missing before its retention deadline")]
    BodyMissing,
    #[error("the Message page cursor is invalid for this mailbox")]
    Page,
    #[error("the Message capacity limit was reached")]
    Capacity,
    #[error("the Message ledger record is invalid")]
    InvalidRecord,
    #[error("the Message ledger operation failed")]
    Storage,
    #[error("the Message commit could not be confirmed")]
    CommitUnknown,
    #[error("the Message commit could not be confirmed")]
    DeliveryCommitUnknown(Vec<MessageEndpoint>),
}

impl From<LedgerError> for MessageError {
    fn from(error: LedgerError) -> Self {
        match error {
            LedgerError::WorkerCredentialRejected | LedgerError::SeatBindingChanged => Self::Source,
            LedgerError::MemberObservationUnavailable => Self::ObservationUnavailable,
            LedgerError::ContainsSecret => Self::Secret,
            LedgerError::CommandConflict => Self::Conflict,
            LedgerError::EventKindUnavailable
            | LedgerError::InvalidEvent
            | LedgerError::InvalidCommand => Self::InvalidRecord,
            _ => Self::Storage,
        }
    }
}

/// The public part of a committed Message, independent of content retention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageReceipt {
    pub id: String,
    pub source: MessageAuthor,
    pub recipient: MessageEndpoint,
    pub accepted_ms: i64,
}

/// Attributed author visible to a Message reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageAuthor {
    Member(MessageEndpoint),
    Operator,
}

/// Authorized write outcome and independent delivery evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageWriteReceipt {
    pub receipt: MessageReceipt,
    pub notice: MessageNotice,
}

/// A preparation accepted under the original sender's verified placement.
#[derive(Debug, PartialEq, Eq)]
pub struct MessagePreparation {
    pub command_id: String,
    pub deadline_ms: i64,
    pub recipient: MessageEndpoint,
}

/// A side-effect-free reconciliation result.
#[derive(Debug, PartialEq, Eq)]
pub enum MessageOutcome {
    Recorded(MessageWriteReceipt),
    Announcement(AnnouncementReceipt),
    Pending { remaining_ms: i64 },
    NotRecorded,
    Unavailable,
}

/// An authorized view of a Message. A missing body has expired.
pub struct MessageRead {
    pub receipt: MessageReceipt,
    pub body: Option<String>,
}

/// Inbox contents in newest-first order.
pub struct MessagePage {
    pub messages: Vec<MessageRead>,
    pub next: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Intent {
    source: MessagePlacement,
    recipient: MessagePlacement,
    route: MessageRoute,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<PinnedName>,
    digest: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct PinnedName {
    name: TeamName,
    allocation_event_id: String,
}

/// A requested destination before it is pinned inside the ledger writer fence.
pub enum MessageDestination<'a> {
    Route(MessageRoute),
    ExactOwnMember(MemberId),
    TeamName(TeamName),
    AllCoordinators(AnnouncementAudience<'a>),
}

impl From<MessageRoute> for MessageDestination<'_> {
    fn from(route: MessageRoute) -> Self {
        Self::Route(route)
    }
}

#[derive(Serialize, Deserialize)]
struct PagePosition {
    version: u8,
    endpoint: MessageEndpoint,
    high: i64,
    before: i64,
}

#[derive(FromRow)]
struct PreparationRow {
    intent: String,
    deadline_ms: i64,
    announcement: i32,
}

#[derive(FromRow)]
struct StoredMessage {
    command_id: String,
    intent: String,
    accepted_ms: i64,
    announcement: i32,
}

#[derive(FromRow)]
struct ReadRow {
    sequence: i64,
    command_id: String,
    source_team: String,
    source_member: String,
    source_operator: Option<String>,
    recipient_team: String,
    recipient_member: String,
    accepted_ms: i64,
    expires_ms: i64,
    body: Option<Vec<u8>>,
}

impl ReadRow {
    fn into_message(self, now: i64) -> Result<MessageRead, MessageError> {
        if self.expires_ms > now && self.body.is_none() {
            return Err(MessageError::BodyMissing);
        }
        Ok(MessageRead {
            receipt: MessageReceipt {
                id: message_id(&self.command_id),
                source: if self.source_operator.is_some() {
                    MessageAuthor::Operator
                } else {
                    MessageAuthor::Member(MessageEndpoint {
                        team: RunId(self.source_team),
                        member: MemberId(self.source_member),
                    })
                },
                recipient: MessageEndpoint {
                    team: RunId(self.recipient_team),
                    member: MemberId(self.recipient_member),
                },
                accepted_ms: self.accepted_ms,
            },
            body: self
                .body
                .map(String::from_utf8)
                .transpose()
                .map_err(|_| MessageError::Storage)?,
        })
    }
}

pub(super) fn message_id(command: &str) -> String {
    format!("message:{command}")
}

fn encode<T: Serialize>(value: &T) -> Result<String, MessageError> {
    serde_json::to_string(value).map_err(|_| MessageError::Storage)
}

fn decode_intent(value: &str) -> Result<Intent, MessageError> {
    serde_json::from_str(value).map_err(|_| MessageError::Storage)
}

fn intent_digest(command: &str, body_sha256: [u8; 32]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"azami/team-message/v1\0");
    digest.update(command.as_bytes());
    digest.update(body_sha256);
    digest.finalize().into()
}

fn receipt(
    command: &str,
    accepted_ms: i64,
    intent: Intent,
    notice: MessageNotice,
) -> MessageWriteReceipt {
    MessageWriteReceipt {
        receipt: MessageReceipt {
            id: message_id(command),
            source: MessageAuthor::Member(intent.source.endpoint),
            recipient: intent.recipient.endpoint,
            accepted_ms,
        },
        notice,
    }
}

async fn finish<T>(
    tx: LedgerWriteTx,
    result: Result<T, MessageError>,
    writes_message: bool,
) -> Result<T, MessageError> {
    match result {
        Ok(value) => {
            tx.0.complete(true).await.map_err(|_| {
                if writes_message {
                    MessageError::CommitUnknown
                } else {
                    MessageError::Storage
                }
            })?;
            Ok(value)
        }
        Err(error) => {
            if tx.0.complete(false).await.is_err() && writes_message {
                return Err(MessageError::CommitUnknown);
            }
            Err(error)
        }
    }
}

async fn load_team(
    tx: &mut LedgerTransaction,
    team: &RunId,
) -> Result<Option<(Run, Vec<super::LedgerEvent>)>, MessageError> {
    let rows = read_run_events_through(tx.connection(), team, i64::MAX).await?;
    replay_team(rows)
}

fn replay_team(
    rows: Vec<super::LedgerEvent>,
) -> Result<Option<(Run, Vec<super::LedgerEvent>)>, MessageError> {
    if rows.is_empty() {
        return Ok(None);
    }
    let events = rows
        .iter()
        .map(|row| row.entry.event.clone())
        .collect::<Vec<_>>();
    #[cfg(test)]
    tests::record_replay(rows.len());
    let run = Run::replay(&events).map_err(|_| MessageError::Storage)?;
    Ok(Some((run, rows)))
}

fn placement(
    team: &Run,
    history: &[super::LedgerEvent],
    member: &MemberId,
) -> Option<MessagePlacement> {
    Some(MessagePlacement {
        endpoint: MessageEndpoint {
            team: team.id().clone(),
            member: member.clone(),
        },
        role: team.member_role(member)?.clone(),
        epoch: placement_event_id(history, member)?.into(),
    })
}

/// Candidate identity from the Member credential registry. Storage verifies it
/// against the placement in the ledger transaction.
#[derive(Clone, Copy)]
pub struct MessageScope<'a> {
    pub team: &'a RunId,
    pub member: &'a MemberId,
    pub binding: &'a SeatBinding,
    pub credential: (&'a str, &'a [u8; 32]),
    pub confirm_live: &'a (dyn Fn(&MessagePlacement) -> Result<(), LedgerError> + Sync),
    pub commit_gate: Option<&'a std::sync::Arc<tokio::sync::Mutex<()>>>,
}

async fn source(
    tx: &mut LedgerTransaction,
    scope: MessageScope<'_>,
) -> Result<(Run, Vec<super::LedgerEvent>, MessagePlacement), MessageError> {
    let result = source_placement(tx, scope).await?;
    (scope.confirm_live)(&result.2)?;
    Ok(result)
}

// Only an observation gap may be deferred until after the scoped lookup.
fn reject_changed_source(
    scope: MessageScope<'_>,
    actor: &MessagePlacement,
) -> Result<(), LedgerError> {
    match (scope.confirm_live)(actor) {
        Ok(()) | Err(LedgerError::MemberObservationUnavailable) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn source_placement(
    tx: &mut LedgerTransaction,
    scope: MessageScope<'_>,
) -> Result<(Run, Vec<super::LedgerEvent>, MessagePlacement), MessageError> {
    let (origin, digest) = scope.credential;
    crate::workers::require_worker_on_connection(
        tx.connection(),
        &scope.binding.node_id,
        origin,
        digest,
    )
    .await?;
    let (team, history) = load_team(tx, scope.team)
        .await?
        .ok_or(MessageError::Source)?;
    let current = placement(&team, &history, scope.member).ok_or(MessageError::Source)?;
    if team.is_ended()
        || team.occupant(&current.role) != Some(scope.member)
        || team.seat_binding(scope.member) != Some(scope.binding)
    {
        return Err(MessageError::Source);
    }
    Ok((team, history, current))
}

async fn member_placement(
    tx: &mut LedgerTransaction,
    seat: &mut CurrentSeat,
) -> Result<MessagePlacement, MessageError> {
    Ok(MessagePlacement {
        endpoint: MessageEndpoint {
            team: RunId(seat.team_id.clone()),
            member: MemberId(seat.member_id.clone()),
        },
        role: seat.role(tx).await?,
        epoch: seat.placement_event_id.clone(),
    })
}

async fn current_message_source(
    tx: &mut LedgerTransaction,
    scope: MessageScope<'_>,
) -> Result<MessagePlacement, MessageError> {
    crate::workers::require_worker_on_connection(
        tx.connection(),
        &scope.binding.node_id,
        scope.credential.0,
        scope.credential.1,
    )
    .await?;
    let mut seat = current_message_member_seat(tx, scope.team, scope.member)
        .await?
        .filter(|seat| &seat.binding() == scope.binding)
        .ok_or(MessageError::Source)?;
    member_placement(tx, &mut seat).await
}

async fn other_member_destination(
    tx: &mut LedgerTransaction,
    team: &RunId,
    member: &MemberId,
) -> Result<(MessagePlacement, SeatBinding), MessageError> {
    let mut seat = current_message_member_seat(tx, team, member)
        .await?
        .ok_or(MessageError::DestinationUnavailable)?;
    let placement = member_placement(tx, &mut seat).await?;
    seat_destination(tx, &seat, placement).await
}

async fn seat_destination(
    tx: &mut LedgerTransaction,
    seat: &CurrentSeat,
    placement: MessagePlacement,
) -> Result<(MessagePlacement, SeatBinding), MessageError> {
    let registered = query!(tx, |conn| {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM azami_worker_registrations WHERE node_id = $1 AND worker_digest IS NOT NULL AND NOT revoked)")
            .bind(&seat.node_id).fetch_one(conn)
    })?;
    if !registered {
        return Err(MessageError::DestinationUnavailable);
    }
    Ok((placement, seat.binding()))
}

async fn message_team_start(
    tx: &mut LedgerTransaction,
    team: &RunId,
) -> Result<(azami_formation::RoleId, Option<String>), MessageError> {
    let row = query!(tx, |conn| {
        sqlx::query_as::<_, super::EventRow>(super::READ_MESSAGE_TEAM_START)
            .bind(&team.0)
            .fetch_optional(conn)
    })?
    .ok_or(MessageError::DestinationUnavailable)?;
    #[cfg(test)]
    tests::record_point_event();
    match row.decode()?.entry.event.transition {
        RunTransition::Start(start) => Ok((start.definition.coordinator, None)),
        RunTransition::StartWithSeating {
            start, operator_id, ..
        } => Ok((start.definition.coordinator, Some(operator_id))),
        _ => Err(MessageError::Storage),
    }
}

async fn check_own_member_route(
    tx: &mut LedgerTransaction,
    actor: &MessagePlacement,
    route: &MessageRoute,
) -> Result<(), MessageError> {
    let sender = &actor.endpoint.member;
    // The common peer case does not need to read the Team's coordinator Role.
    if route.allows(true, true, false, sender) {
        return Ok(());
    }
    let (coordinator, _) = message_team_start(tx, &actor.endpoint.team).await?;
    if route.allows(true, true, actor.role == coordinator, sender) {
        Ok(())
    } else {
        Err(MessageError::DestinationUnavailable)
    }
}

async fn projected_destination(
    tx: &mut LedgerTransaction,
    actor: &MessagePlacement,
    route: &MessageRoute,
) -> Result<(MessagePlacement, SeatBinding), MessageError> {
    let source_team = &actor.endpoint.team;
    if let MessageRoute::OwnMember(member) = route {
        check_own_member_route(tx, actor, route).await?;
        return other_member_destination(tx, source_team, member).await;
    }
    let target_team = route.team(source_team);
    let same_team = target_team == source_team;
    let (coordinator, owner) = message_team_start(tx, source_team).await?;
    let is_coordinator = actor.role == coordinator;
    if !same_team && !is_coordinator {
        return Err(MessageError::CrossTeamCoordinatorRequired);
    }
    let sender = &actor.endpoint.member;
    if !route.allows(same_team, owner.is_some(), is_coordinator, sender) {
        return Err(MessageError::DestinationUnavailable);
    }
    let target_coordinator = if same_team {
        coordinator
    } else {
        let (target_coordinator, target_owner) = message_team_start(tx, target_team).await?;
        if !route.allows(same_team, owner == target_owner, is_coordinator, sender) {
            return Err(MessageError::DestinationUnavailable);
        }
        target_coordinator
    };
    for mut seat in current_team_seats(tx, target_team).await? {
        let placement = member_placement(tx, &mut seat).await?;
        if placement.role == target_coordinator {
            return seat_destination(tx, &seat, placement).await;
        }
    }
    Err(MessageError::DestinationUnavailable)
}

async fn member_selector(
    tx: &mut LedgerTransaction,
    team: &RunId,
    selector: &MemberId,
) -> Result<CurrentSeat, MessageError> {
    if let Some(seat) = current_message_member_seat(tx, team, selector).await? {
        return Ok(seat);
    }
    let mut seats = Vec::new();
    for mut seat in current_team_seats(tx, team).await? {
        seats.push((seat.role(tx).await?, seat));
    }
    let index = azami_formation::select_member(
        &selector.0,
        seats
            .iter()
            .enumerate()
            .map(|(index, (role, seat))| (seat.member_id.as_str(), role.0.as_str(), index)),
    )
    .ok_or(MessageError::DestinationUnavailable)?;
    Ok(seats.swap_remove(index).1)
}

async fn named_message_team(
    tx: &mut LedgerTransaction,
    actor: &MessagePlacement,
    name: &TeamName,
) -> Result<(RunId, Option<String>), MessageError> {
    let source = &actor.endpoint.team;
    let (coordinator, owner) = message_team_start(tx, source).await?;
    let can_send_across_teams = actor.role == coordinator;
    let unavailable = || {
        if can_send_across_teams {
            MessageError::DestinationUnavailable
        } else {
            MessageError::CrossTeamCoordinatorRequired
        }
    };
    let owner = owner.ok_or_else(unavailable)?;
    let allocation = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "SELECT run_id, allocation_event_id FROM azami_active_team_names
             WHERE operator_id = $1 AND name = $2 AND ($3 OR run_id = $4)",
        )
        .bind(&owner)
        .bind(name.as_str())
        .bind(can_send_across_teams)
        .bind(&source.0)
        .fetch_optional(conn)
    })?;
    if let Some((run, event)) = allocation {
        return Ok((RunId(run), Some(event)));
    }
    let reference =
        azami_formation::ShortReference::parse(name.as_str()).ok_or_else(unavailable)?;
    let candidates = query!(tx, |conn| {
        sqlx::query_scalar::<_, String>(
            "SELECT run_id FROM azami_active_team_names
             WHERE operator_id = $1 AND run_id LIKE $2 AND ($3 OR run_id = $4)",
        )
        .bind(owner)
        .bind(format!("run:start-{reference}%"))
        .bind(can_send_across_teams)
        .bind(&source.0)
        .fetch_all(conn)
    })?;
    candidates
        .into_iter()
        .find(|run| azami_formation::ShortReference::from_team_id(run) == Some(reference))
        .map(|run| (RunId(run), None))
        .ok_or_else(unavailable)
}

async fn preparation(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<Option<PreparationRow>, MessageError> {
    query!(tx, |conn| {
        sqlx::query_as::<_, PreparationRow>(
            "SELECT intent, deadline_ms, announcement FROM azami_message_preparations WHERE command_id = $1",
        )
        .bind(command)
        .fetch_optional(conn)
    })
}

async fn recorded(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<Option<StoredMessage>, MessageError> {
    query!(tx, |conn| {
        sqlx::query_as::<_, StoredMessage>(
            "SELECT command_id, intent, accepted_ms, announcement FROM azami_messages WHERE command_id = $1",
        )
        .bind(command)
        .fetch_optional(conn)
    })
}

async fn remove_preparation(tx: &mut LedgerWriteTx, command: &str) -> Result<(), MessageError> {
    execute!(tx, |conn| {
        sqlx::query("DELETE FROM azami_message_preparations WHERE command_id = $1")
            .bind(command)
            .execute(conn)
    })?;
    Ok(())
}

/// Fresh preparation carries a destination. Renewal only carries an existing ID.
pub enum MessageEntryIntent<'a> {
    Fresh(MessageDestination<'a>),
    Resume(String),
}

fn new_command_id() -> Result<String, MessageError> {
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| MessageError::Storage)?;
    Ok(format!("message-write-{}", hex::encode(random)))
}

async fn check_new_ids(tx: &mut LedgerTransaction, ids: &[String]) -> Result<(), MessageError> {
    macro_rules! collision_sql {
        ($ids:literal) => {
            concat!(
                "WITH proposed(id) AS (", $ids, ")
                SELECT EXISTS (
                    SELECT 1 FROM proposed
                    WHERE EXISTS (SELECT 1 FROM azami_message_preparations WHERE command_id = proposed.id)
                       OR EXISTS (SELECT 1 FROM azami_ledger_command_results WHERE command_id = proposed.id)
                       OR EXISTS (SELECT 1 FROM azami_ledger_events WHERE command_id = proposed.id)
                )"
            )
        };
    }
    let encoded = encode(&ids)?;
    let collision: bool = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar(collision_sql!("SELECT value FROM json_each($1)"))
                .bind(encoded)
                .fetch_one(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar(collision_sql!(
                "SELECT jsonb_array_elements_text($1::text::jsonb)"
            ))
            .bind(encoded)
            .fetch_one(conn)
            .await
        }
    }
    .map_err(|_| MessageError::Storage)?;
    if collision {
        return Err(MessageError::Conflict);
    }
    Ok(())
}

async fn reserve_preparation(
    tx: &mut LedgerWriteTx,
    sender: SenderColumns<'_>,
    announcement: i32,
    intent: impl FnOnce(&str) -> Result<String, MessageError> + Send,
) -> Result<(String, i64), MessageError> {
    let full = query!(tx, |conn| sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM azami_message_preparations LIMIT 1 OFFSET 4095)
        OR EXISTS (SELECT 1 FROM azami_message_preparations WHERE source_team = $1
            AND source_member = $2 AND source_operator IS NOT DISTINCT FROM $3 LIMIT 1 OFFSET 63)"
    )
    .bind(sender.team)
    .bind(sender.member)
    .bind(sender.operator)
    .fetch_one(conn))?;
    if full {
        return Err(MessageError::Capacity);
    }
    let id = new_command_id()?;
    if announcement != 0 {
        check_new_ids(&mut tx.0, std::slice::from_ref(&id)).await?;
    }
    let deadline = database_time_ms(tx).await? + PREPARE_MS;
    let encoded = intent(&id)?;
    execute!(tx, |conn| {
        sqlx::query(
        "INSERT INTO azami_message_preparations
         (command_id, source_team, source_member, deadline_ms, intent, announcement, source_operator)
         VALUES ($1, $2, $3, $4, $5, $6, $7)"
    ).bind(&id).bind(sender.team).bind(sender.member).bind(deadline).bind(encoded)
        .bind(announcement).bind(sender.operator).execute(conn)
    })?;
    Ok((id, deadline))
}

async fn reserve_message(
    tx: &mut LedgerWriteTx,
    actor: &MessagePlacement,
    address: MessageDestination<'_>,
    body_sha256: [u8; 32],
) -> Result<MessagePreparation, MessageError> {
    let (route, name, recipient) = match address {
        MessageDestination::AllCoordinators(_) => {
            return Err(MessageError::DestinationUnavailable);
        }
        MessageDestination::Route(MessageRoute::OwnMember(selector)) => {
            let team = &actor.endpoint.team;
            let mut seat = member_selector(&mut tx.0, team, &selector).await?;
            let route = MessageRoute::OwnMember(MemberId(seat.member_id.clone()));
            check_own_member_route(&mut tx.0, actor, &route).await?;
            let placement = member_placement(&mut tx.0, &mut seat).await?;
            let (recipient, _) = seat_destination(&mut tx.0, &seat, placement).await?;
            (route, None, recipient)
        }
        MessageDestination::ExactOwnMember(member) => {
            let route = MessageRoute::OwnMember(member);
            let (recipient, _) = projected_destination(&mut tx.0, actor, &route).await?;
            (route, None, recipient)
        }
        MessageDestination::Route(route) => {
            let (recipient, _) = projected_destination(&mut tx.0, actor, &route).await?;
            (route, None, recipient)
        }
        MessageDestination::TeamName(name) => {
            let (target, allocation_event_id) = named_message_team(&mut tx.0, actor, &name).await?;
            let route = MessageRoute::TeamCoordinator(target);
            let (recipient, _) = projected_destination(&mut tx.0, actor, &route).await?;
            (
                route,
                allocation_event_id.map(|allocation_event_id| PinnedName {
                    name,
                    allocation_event_id,
                }),
                recipient,
            )
        }
    };
    let recipient_endpoint = recipient.endpoint.clone();
    let (command_id, deadline_ms) =
        reserve_preparation(tx, SenderColumns::member(&actor.endpoint), 0, |id| {
            encode(&Intent {
                source: actor.clone(),
                recipient,
                route,
                name,
                digest: intent_digest(id, body_sha256),
            })
        })
        .await?;
    Ok(MessagePreparation {
        command_id,
        deadline_ms,
        recipient: recipient_endpoint,
    })
}

async fn current_message_placements(
    tx: &mut LedgerTransaction,
    query: crate::MemberEntryQuery<'_>,
    credential: (&str, &[u8; 32]),
) -> Result<Vec<crate::MemberPlacement>, MessageError> {
    crate::workers::require_worker_on_connection(
        tx.connection(),
        &query.binding.node_id,
        credential.0,
        credential.1,
    )
    .await?;
    let seats = current_message_seats_at(tx, query.binding).await?;
    let mut placements = Vec::new();
    for seat in seats {
        if query.team.is_some_and(|team| team.0 != seat.team_id)
            || query
                .team_name
                .is_some_and(|name| Some(name.as_str()) != seat.team_name.as_deref())
        {
            continue;
        }
        placements.push(seat.into_member_placement(tx).await?);
    }
    placements
        .sort_by(|a, b| (&a.seat.run.0, &a.seat.member.0).cmp(&(&b.seat.run.0, &b.seat.member.0)));
    Ok(placements)
}

impl Storage {
    /// Select the verified sender, reserve or verify the ID, and issue proof under one writer fence.
    ///
    /// # Errors
    /// Rolls back a fresh reservation if selection, reservation, or proof issuance fails.
    pub async fn prepare_entry_message<T: Send, E: Send, V: Send>(
        &self,
        query: crate::MemberEntryQuery<'_>,
        credential: (&str, &[u8; 32]),
        intent: MessageEntryIntent<'_>,
        body_sha256: [u8; 32],
        select: impl FnOnce(Vec<crate::MemberPlacement>) -> Result<(crate::MemberPlacement, V), E>
        + Send,
        issue: impl FnOnce(crate::MemberPlacement, V, String, bool) -> Result<T, E> + Send,
    ) -> Result<Result<T, E>, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let announcement = matches!(
                intent,
                MessageEntryIntent::Fresh(MessageDestination::AllCoordinators(_))
            );
            let mut owners = std::collections::HashMap::new();
            let placements = if !announcement
                && query.authorize.is_none()
                && !query.infer_task
                && !query.allow_ended_coordinator
            {
                current_message_placements(&mut tx.0, query, credential).await?
            } else {
                super::member_entry::read_member_placements_inspecting(
                    &mut tx.0,
                    query,
                    credential,
                    announcement,
                    |team, _, preferred, other| {
                        if announcement {
                            for placement in preferred.iter().chain(other) {
                                if let Ok(owner) =
                                    announcements::coordinator_owner(&team, &placement.seat.role)
                                {
                                    owners.insert(placement.event_id.clone(), owner.to_owned());
                                }
                            }
                        }
                    },
                )
                .await?
            };
            let (placement, observation) = match select(placements) {
                Ok(selected) => selected,
                Err(error) => return Ok(Err(error)),
            };
            let actor = MessagePlacement {
                endpoint: MessageEndpoint {
                    team: placement.seat.run.clone(),
                    member: placement.seat.member.clone(),
                },
                role: placement.seat.role.clone(),
                epoch: placement.event_id.clone(),
            };
            let (command_id, announcement) = match intent {
                MessageEntryIntent::Fresh(MessageDestination::AllCoordinators(audience)) => {
                    let owner = owners.get(&actor.epoch).ok_or(MessageError::Source)?;
                    let id = announcements::reserve(
                        &mut tx,
                        announcements::Sender::Member(actor),
                        owner,
                        Some(query.binding),
                        body_sha256,
                        audience,
                    )
                    .await?;
                    (id, true)
                }
                MessageEntryIntent::Fresh(address) => {
                    let id = reserve_message(&mut tx, &actor, address, body_sha256)
                        .await?
                        .command_id;
                    (id, false)
                }
                MessageEntryIntent::Resume(id) => {
                    let announcement = announcements::verify_resume(
                        &mut tx,
                        &announcements::Sender::Member(actor.clone()),
                        &id,
                        body_sha256,
                    )
                    .await?;
                    (id, announcement)
                }
            };
            Ok(issue(placement, observation, command_id, announcement))
        }
        .await;
        if matches!(&result, Ok(Err(_))) {
            tx.0.complete(false).await?;
            return result;
        }
        finish(tx, result, false).await
    }

    /// Pin the source and immutable recipient before the body is submitted.
    ///
    /// # Errors
    /// Returns an authority, quota, or storage error without recording text.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn prepare_message<'a>(
        &self,
        scope: MessageScope<'_>,
        address: impl Into<MessageDestination<'a>> + Send,
        body_sha256: [u8; 32],
    ) -> Result<MessagePreparation, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let actor = current_message_source(&mut tx.0, scope).await?;
            let prepared = reserve_message(&mut tx, &actor, address.into(), body_sha256).await?;
            (scope.confirm_live)(&actor)?;
            Ok(prepared)
        }
        .await;
        finish(tx, result, false).await
    }

    /// Commit an open preparation once, or replay its original receipt.
    ///
    /// # Errors
    /// Returns a redacted validation, authority, quota or storage failure.
    #[cfg(test)]
    async fn submit_message(
        &self,
        scope: MessageScope<'_>,
        command: &str,
        body: impl AsRef<[u8]> + Send,
    ) -> Result<MessageWriteReceipt, MessageError> {
        self.submit_entry_message(scope, command, body, || Ok(()))
            .await
    }

    /// Submit using admission consumed within the writer transaction.
    ///
    /// # Errors
    /// Returns authority, validation, quota or commit failures.
    pub async fn submit_entry_message(
        &self,
        scope: MessageScope<'_>,
        command: &str,
        body: impl AsRef<[u8]> + Send,
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<MessageWriteReceipt, MessageError> {
        self.submit_message_with_route(scope, command, body, consume, None)
            .await
    }

    /// Record a Message with its durable delivery row in the same transaction.
    ///
    /// # Errors
    /// Returns the same errors as the legacy writer.
    pub async fn submit_direct_message(
        &self,
        scope: MessageScope<'_>,
        command: &str,
        body: &[u8],
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
        legacy: &(dyn Fn(&SeatBinding) -> bool + Sync),
    ) -> Result<MessageWriteReceipt, MessageError> {
        self.submit_message_with_route(scope, command, body, consume, Some(legacy))
            .await
    }

    async fn submit_message_with_route(
        &self,
        scope: MessageScope<'_>,
        command: &str,
        body: impl AsRef<[u8]> + Send,
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
        legacy: Option<&(dyn Fn(&SeatBinding) -> bool + Sync)>,
    ) -> Result<MessageWriteReceipt, MessageError> {
        let body = body.as_ref();
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut commit_guard = None;
        let result = async {
            let actor = current_message_source(&mut tx.0, scope).await?;
            (scope.confirm_live)(&actor)?;
            consume()?;
            let digest = intent_digest(command, Sha256::digest(body).into());
            if let Some(row) = recorded(&mut tx.0, command).await? {
                if row.announcement != 0 {
                    return Err(MessageError::OutcomeUnavailable);
                }
                let intent = decode_intent(&row.intent)?;
                if intent.source != actor {
                    return Err(MessageError::OutcomeUnavailable);
                }
                if intent.digest != digest {
                    return Err(MessageError::Conflict);
                }
                let notice = message_notices::state(&mut tx.0, command).await?;
                (scope.confirm_live)(&actor)?;
                return Ok(Ok(receipt(
                    &row.command_id,
                    row.accepted_ms,
                    intent,
                    notice,
                )));
            }
            let Some(prepared) = preparation(&mut tx.0, command).await? else {
                if close_unrecorded(&mut tx, command).await? {
                    (scope.confirm_live)(&actor)?;
                    return Ok(Err(MessageError::NotRecorded));
                }
                return Err(MessageError::OutcomeUnavailable);
            };
            if prepared.announcement != 0 {
                return Err(MessageError::OutcomeUnavailable);
            }
            let intent = decode_intent(&prepared.intent)?;
            if intent.source != actor {
                return Err(MessageError::OutcomeUnavailable);
            }
            let now = database_time_ms(&mut tx).await?;
            if prepared.deadline_ms <= now {
                if close_unrecorded(&mut tx, command).await? {
                    (scope.confirm_live)(&actor)?;
                    return Ok(Err(MessageError::NotRecorded));
                }
                return Err(MessageError::OutcomeUnavailable);
            }
            if intent.digest != digest || recorded_range(tx.connection(), command).await?.is_some()
            {
                return Err(MessageError::Conflict);
            }
            message_savepoint(&mut tx, "SAVEPOINT message_submission").await?;
            let pending = async {
                if let Some(pinned) = &intent.name {
                    let (target, allocation) = named_message_team(&mut tx.0, &actor, &pinned.name)
                        .await
                        .map_err(|error| match error {
                            MessageError::DestinationUnavailable => {
                                MessageError::DestinationChanged
                            }
                            error => error,
                        })?;
                    if allocation.as_deref() != Some(pinned.allocation_event_id.as_str())
                        || target != intent.recipient.endpoint.team
                    {
                        return Err(MessageError::DestinationChanged);
                    }
                }
                let (recipient, binding) =
                    projected_destination(&mut tx.0, &actor, &intent.route).await?;
                if recipient != intent.recipient {
                    return Err(MessageError::DestinationChanged);
                }
                validate_message_body(body)?;
                let awaiting_session = binding.awaiting_session();
                let legacy_route = !awaiting_session
                    && (legacy.is_none_or(|legacy| legacy(&binding))
                        || direct::window(&mut tx, &recipient.endpoint)
                            .await?
                            .is_none());
                let event = NewLedgerEvent {
                    event_id: message_id(command),
                    occurred_at: now,
                    source_at: None,
                    actor: LedgerActor {
                        expected_placement_event: None,
                        member: Some(actor.endpoint.member.clone()),
                        role: Some(actor.role.clone()),
                        session_id: Some(scope.binding.session_id.clone()),
                    },
                    node_id: Some(scope.binding.node_id.clone()),
                    command_id: Some(command.into()),
                    causation_id: None,
                    event: RunEvent {
                        run: actor.endpoint.team.clone(),
                        transition: RunTransition::RecordMessage {
                            by: actor.endpoint.member.clone(),
                        },
                    },
                };
                let sequence = record_message(
                    &mut tx,
                    &event,
                    None,
                    MessageRecord {
                        command,
                        now,
                        sender: SenderColumns::member(&intent.source.endpoint),
                        recipient: &intent.recipient.endpoint,
                        encoded: &prepared.intent,
                        body,
                        announcement: 0,
                    },
                )
                .await?;
                let direct_notice = if legacy.is_some() || awaiting_session {
                    Some(direct::register(&mut tx, sequence, command, &recipient.endpoint).await?)
                } else {
                    None
                };
                let notice = if legacy_route {
                    message_notices::register(
                        &mut tx,
                        command,
                        message_notices::NoticeKind::Message(&event.event_id),
                        &recipient.endpoint,
                        binding,
                        now,
                    )
                    .await?
                } else {
                    direct_notice.expect("the direct route recorded a row")
                };
                remove_preparation(&mut tx, command).await?;
                commit_guard = self.fence_message_commit(scope, &actor).await?;
                Ok(receipt(command, now, intent, notice))
            }
            .await;
            match pending {
                Ok(receipt) => {
                    message_savepoint(&mut tx, "RELEASE SAVEPOINT message_submission").await?;
                    Ok(Ok(receipt))
                }
                Err(
                    error @ (MessageError::Body(_)
                    | MessageError::Encoding
                    | MessageError::Secret
                    | MessageError::DestinationUnavailable
                    | MessageError::DestinationChanged
                    | MessageError::Capacity),
                ) => {
                    close_submission(&mut tx, command, true).await?;
                    (scope.confirm_live)(&actor).map_err(|_| MessageError::CommitUnknown)?;
                    Ok(Err(error))
                }
                Err(error) => Err(error),
            }
        }
        .await;
        self.finish_message_submission(tx, result, commit_guard, |receipt| {
            vec![receipt.receipt.recipient]
        })
        .await
    }

    async fn fence_message_commit(
        &self,
        scope: MessageScope<'_>,
        actor: &MessagePlacement,
    ) -> Result<Option<tokio::sync::OwnedMutexGuard<()>>, MessageError> {
        let guard = if let Some(gate) = scope.commit_gate {
            #[cfg(feature = "test-fixtures")]
            self.wait_before_owned_gate().await;
            Some(std::sync::Arc::clone(gate).lock_owned().await)
        } else {
            None
        };
        (scope.confirm_live)(actor)?;
        Ok(guard)
    }

    async fn finish_message_submission<T>(
        &self,
        tx: LedgerWriteTx,
        result: Result<Result<T, MessageError>, MessageError>,
        guard: Option<tokio::sync::OwnedMutexGuard<()>>,
        recipients: impl FnOnce(T) -> Vec<MessageEndpoint>,
    ) -> Result<T, MessageError> {
        let receipt = match result {
            Ok(Ok(receipt)) => receipt,
            other => {
                if let Some(guard) = guard {
                    self.complete_with_guard(tx, guard, other.is_ok())
                        .await
                        .map_err(|_| MessageError::CommitUnknown)?;
                    return other?;
                }
                return finish(tx, other, true).await?;
            }
        };
        let completion = if let Some(guard) = guard {
            self.complete_with_guard(tx, guard, true)
                .await
                .map_err(|_| MessageError::CommitUnknown)
        } else {
            finish(tx, Ok(()), true).await
        };
        #[cfg(feature = "test-fixtures")]
        let completion = if completion.is_ok()
            && self
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            Err(MessageError::CommitUnknown)
        } else {
            completion
        };
        match completion {
            Ok(()) => Ok(receipt),
            Err(_) => Err(MessageError::DeliveryCommitUnknown(recipients(receipt))),
        }
    }

    /// Inspect the current outcome without submitting a Message.
    /// Expired preparations may be closed under the writer fence.
    ///
    /// # Errors
    /// Returns an authority or storage error without revealing another outcome.
    pub async fn lookup_message(
        &self,
        scope: MessageScope<'_>,
        command: &str,
    ) -> Result<MessageOutcome, MessageError> {
        let mut read = self.begin_ledger_read().await?.0;
        let result = lookup_member_outcome(&mut read, scope, command).await;
        read.complete(result.is_ok()).await?;
        let (outcome, actor) = result?;
        let (outcome, actor) = if outcome == MessageOutcome::NotRecorded {
            let mut write = crate::ledger::ledger_write!(self).await?;
            let result = async {
                let (outcome, actor) = lookup_member_outcome(&mut write.0, scope, command).await?;
                Ok((settle_lookup(&mut write, command, outcome).await?, actor))
            }
            .await;
            finish(write, result, false).await?
        } else {
            (outcome, actor)
        };
        if let Some(actor) = actor {
            (scope.confirm_live)(&actor)?;
        }
        Ok(outcome)
    }

    /// Seal a definitively rejected preparation after checking its original source.
    ///
    /// # Errors
    /// Returns an authority or storage failure. This cannot erase a receipt.
    #[cfg(test)]
    async fn seal_message(
        &self,
        scope: MessageScope<'_>,
        command: &str,
    ) -> Result<(), MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let (_, _, actor) = source(&mut tx.0, scope).await?;
            if let Some(row) = preparation(&mut tx.0, command).await?
                && decode_intent(&row.intent)?.source == actor
            {
                remove_preparation(&mut tx, command).await?;
            }
            Ok(())
        }
        .await;
        finish(tx, result, false).await
    }
}

async fn lookup_member_outcome(
    tx: &mut LedgerTransaction,
    scope: MessageScope<'_>,
    command: &str,
) -> Result<(MessageOutcome, Option<MessagePlacement>), MessageError> {
    let actor = match current_message_source(tx, scope).await {
        Ok(actor) => actor,
        Err(MessageError::Source) => return Ok((MessageOutcome::Unavailable, None)),
        Err(error) => return Err(error),
    };
    reject_changed_source(scope, &actor)?;
    let sender = announcements::Sender::Member(actor.clone());
    let outcome = lookup_outcome(tx, command, &sender).await?;
    let actor = (outcome != MessageOutcome::Unavailable).then_some(actor);
    Ok((outcome, actor))
}

fn is_message_command_id(command: &str) -> bool {
    command.strip_prefix("message-write-").is_some_and(|id| {
        id.len() == 64
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

// Only call after the writer checked the receipt and found no live preparation.
// Retiring an expired row also makes the result final if the database clock moves back.
async fn close_unrecorded(tx: &mut LedgerWriteTx, command: &str) -> Result<bool, MessageError> {
    if !is_message_command_id(command) {
        return Ok(false);
    }
    match recorded_range(tx.connection(), command).await {
        Ok(None) => {
            remove_preparation(tx, command).await?;
            Ok(true)
        }
        Ok(Some(_)) | Err(LedgerError::CommandConflict) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

async fn settle_lookup(
    tx: &mut LedgerWriteTx,
    command: &str,
    outcome: MessageOutcome,
) -> Result<MessageOutcome, MessageError> {
    if outcome == MessageOutcome::NotRecorded && !close_unrecorded(tx, command).await? {
        return Ok(MessageOutcome::Unavailable);
    }
    Ok(outcome)
}

async fn lookup_outcome(
    tx: &mut LedgerTransaction,
    command: &str,
    sender: &announcements::Sender,
) -> Result<MessageOutcome, MessageError> {
    let Some(reference) = azami_formation::ShortReference::parse(command) else {
        return lookup_exact_outcome(tx, command, sender).await;
    };
    let id = resolve_message_command(tx, reference)
        .await?
        .ok_or(MessageError::FullIdRequired)?;
    match lookup_exact_outcome(tx, &id, sender).await? {
        outcome @ (MessageOutcome::Recorded(_) | MessageOutcome::Announcement(_)) => Ok(outcome),
        _ => Err(MessageError::FullIdRequired),
    }
}

// Announcement records use the original sender even when a recipient has left.
async fn lookup_exact_outcome(
    tx: &mut LedgerTransaction,
    command: &str,
    sender: &announcements::Sender,
) -> Result<MessageOutcome, MessageError> {
    use announcements::Sender;

    if let Some(row) = recorded(tx, command).await? {
        if row.announcement != 0 {
            return announcements::lookup_recorded(tx, sender, row).await;
        }
        if let Sender::Member(actor) = sender {
            let intent = decode_intent(&row.intent)?;
            if &intent.source == actor {
                let notice = message_notices::state(tx, command).await?;
                return Ok(MessageOutcome::Recorded(receipt(
                    &row.command_id,
                    row.accepted_ms,
                    intent,
                    notice,
                )));
            }
        }
        return Ok(MessageOutcome::Unavailable);
    }
    if let Some(row) = preparation(tx, command).await? {
        if announcements::matching_digest(row.announcement, &row.intent, sender)?.is_none() {
            return Ok(MessageOutcome::Unavailable);
        }
        let remaining_ms = row.deadline_ms - transaction_time_ms(tx).await?;
        if remaining_ms > 0 {
            return Ok(MessageOutcome::Pending { remaining_ms });
        }
    }
    // This is only a candidate in a read snapshot. Another transaction can
    // have written a Message without committing it yet.
    Ok(if is_message_command_id(command) {
        MessageOutcome::NotRecorded
    } else {
        MessageOutcome::Unavailable
    })
}

async fn close_submission(
    tx: &mut LedgerWriteTx,
    id: &str,
    rollback: bool,
) -> Result<(), MessageError> {
    if rollback {
        message_savepoint(tx, "ROLLBACK TO SAVEPOINT message_submission")
            .await
            .map_err(|_| MessageError::CommitUnknown)?;
    }
    message_savepoint(tx, "RELEASE SAVEPOINT message_submission")
        .await
        .map_err(|_| MessageError::CommitUnknown)?;
    remove_preparation(tx, id)
        .await
        .map_err(|_| MessageError::CommitUnknown)
}

async fn message_savepoint(tx: &mut LedgerWriteTx, sql: &'static str) -> Result<(), MessageError> {
    execute!(tx, |conn| sqlx::query(sql).execute(conn))
        .map(|_| ())
        .map_err(|_| MessageError::CommitUnknown)
}

#[derive(Clone, Copy)]
struct SenderColumns<'a> {
    team: &'a str,
    member: &'a str,
    operator: Option<&'a str>,
}

impl<'a> SenderColumns<'a> {
    fn member(endpoint: &'a MessageEndpoint) -> Self {
        Self {
            team: &endpoint.team.0,
            member: &endpoint.member.0,
            operator: None,
        }
    }
}

async fn charge_body(
    tx: &mut LedgerWriteTx,
    recipient: &MessageEndpoint,
    size: i64,
) -> Result<(), MessageError> {
    let changed = query!(tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "UPDATE azami_message_body_usage SET bytes = bytes + $1
             WHERE team = '' AND member = '' AND bytes + $1 <= 1073741824 RETURNING bytes",
        )
        .bind(size)
        .fetch_optional(conn)
    })?;
    if changed.is_none() {
        return Err(MessageError::Capacity);
    }
    let changed = query!(tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO azami_message_body_usage (team, member, bytes) VALUES ($1, $2, $3)
             ON CONFLICT (team, member) DO UPDATE SET bytes = azami_message_body_usage.bytes + excluded.bytes
             WHERE azami_message_body_usage.bytes + excluded.bytes <= 67108864 RETURNING bytes"
        ).bind(&recipient.team.0).bind(&recipient.member.0).bind(size).fetch_optional(conn)
    })?;
    if changed.is_none() {
        return Err(MessageError::Capacity);
    }
    Ok(())
}

fn validate_message_body(body: &[u8]) -> Result<(), MessageError> {
    if body.len() > azami_formation::message::MESSAGE_BODY_LIMIT {
        return Err(MessageBodyError::TooLarge.into());
    }
    let text = std::str::from_utf8(body).map_err(|_| MessageError::Encoding)?;
    MessageBodyError::validate(text)?;
    if write_secrets::contains_secret(text) {
        return Err(MessageError::Secret);
    }
    Ok(())
}

async fn record_message(
    tx: &mut LedgerWriteTx,
    event: &NewLedgerEvent,
    actor: Option<&azami_formation::SeatingActor>,
    record: MessageRecord<'_>,
) -> Result<i64, MessageError> {
    charge_body(
        tx,
        record.recipient,
        i64::try_from(record.body.len()).map_err(|_| MessageError::Storage)?,
    )
    .await?;
    require_active(
        tx,
        super::transition_fields(&event.event.transition).0,
        SCHEMA_VERSION,
    )
    .await?;
    let sequence = append(tx.connection(), event, actor, None, None).await?;
    record_command_range(
        tx.connection(),
        record.command,
        &event.event.run,
        &[sequence],
    )
    .await?;
    insert_message(tx, sequence, record).await?;
    Ok(sequence)
}

struct MessageRecord<'a> {
    command: &'a str,
    now: i64,
    sender: SenderColumns<'a>,
    recipient: &'a MessageEndpoint,
    encoded: &'a str,
    body: &'a [u8],
    announcement: i32,
}

async fn insert_message(
    tx: &mut LedgerWriteTx,
    sequence: i64,
    record: MessageRecord<'_>,
) -> Result<(), MessageError> {
    let MessageRecord {
        command,
        now,
        sender,
        recipient,
        encoded,
        body,
        announcement,
    } = record;
    execute!(tx, |conn| {
        sqlx::query("INSERT INTO azami_messages (sequence, command_id, source_team, source_member, recipient_team, recipient_member, accepted_ms, expires_ms, schema_version, intent, announcement, source_operator)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1, $9, $10, $11)")
            .bind(sequence).bind(command).bind(sender.team).bind(sender.member)
            .bind(&recipient.team.0).bind(&recipient.member.0).bind(now).bind(now + BODY_MS)
            .bind(encoded).bind(announcement).bind(sender.operator).execute(conn)
    })?;
    execute!(tx, |conn| {
        sqlx::query("INSERT INTO azami_message_bodies (sequence, body) VALUES ($1, $2)")
            .bind(sequence)
            .bind(body)
            .execute(conn)
    })?;
    Ok(())
}

const MESSAGE_VIEW: &str =
    "SELECT m.sequence, m.command_id, m.source_team, m.source_member, m.source_operator,
    m.recipient_team, m.recipient_member, m.accepted_ms, m.expires_ms, b.body
    FROM azami_messages m LEFT JOIN azami_message_bodies b
      ON b.sequence = m.sequence AND m.expires_ms > $1";

// The reference lookup and optional notice use the same identity predicate.
fn short_message_matches(tx: &mut LedgerTransaction, low: &str, high: &str) -> String {
    let suffix_filter = match tx.connection() {
        LedgerConnection::Sqlite(_) => "substr(command_id, 15) NOT GLOB '*[^0-9a-f]*'",
        LedgerConnection::Postgres(_) => "substring(command_id from 15) !~ '[^0-9a-f]'",
    };
    format!(
        "SELECT command_id FROM azami_messages WHERE command_id >= {low} AND command_id < {high}
         AND length(command_id) = 78 AND {suffix_filter} ORDER BY command_id LIMIT 2"
    )
}

pub(super) async fn message_reference_matches(
    tx: &mut LedgerTransaction,
    reference: azami_formation::ShortReference,
    message: &str,
) -> Result<bool, LedgerError> {
    Ok(resolve_message_command(tx, reference)
        .await?
        .is_some_and(|command| message.strip_prefix("message:") == Some(command.as_str())))
}

async fn resolve_message_command(
    tx: &mut LedgerTransaction,
    reference: azami_formation::ShortReference,
) -> Result<Option<String>, LedgerError> {
    let low = format!("message-write-{reference}");
    let high = format!("{low}g");
    let matches = short_message_matches(tx, "$1", "$2");
    let sql = format!("SELECT MIN(command_id) FROM ({matches}) AS matches HAVING COUNT(*) = 1");
    query!(tx, |conn| {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(low)
            .bind(high)
            .fetch_optional(conn)
    })
    .map_err(|_| LedgerError::Read)
}

// The existing unique command ID index constrains the range before selecting
// at most two candidates. Apply the endpoint filter after checking uniqueness.
async fn read_short_message(
    tx: &mut LedgerTransaction,
    reference: azami_formation::ShortReference,
    actor: &MessageEndpoint,
    now: i64,
) -> Result<ReadRow, MessageError> {
    let low = format!("message-write-{reference}");
    let high = format!("{low}g");
    let matches = short_message_matches(tx, "$2", "$3");
    let sql = format!(
         "WITH matches AS ({matches})
          {MESSAGE_VIEW} WHERE m.command_id = (SELECT MIN(command_id) FROM matches HAVING COUNT(*) = 1)
            AND ((m.recipient_team = $4 AND m.recipient_member = $5)
              OR (m.source_team = $4 AND m.source_member = $5))"
    );
    query!(tx, |conn| sqlx::query_as::<_, ReadRow>(
        sqlx::AssertSqlSafe(sql.as_str())
    )
    .bind(now)
    .bind(low)
    .bind(high)
    .bind(&actor.team.0)
    .bind(&actor.member.0)
    .fetch_optional(conn))?
    .ok_or(MessageError::FullIdRequired)
}

// Choose the batch from the partial index before touching bodies. Keep the
// predicate unchanged until refunds and deletion finish under the writer fence.
const MESSAGE_SWEEP_BATCH: &str = "SELECT sequence FROM azami_messages
     WHERE body_swept = 0 AND expires_ms <= $1 ORDER BY expires_ms, sequence LIMIT $2";

fn parse_position(token: &str, endpoint: &MessageEndpoint) -> Result<PagePosition, MessageError> {
    if token.len() > 16_384 {
        return Err(MessageError::Page);
    }
    let bytes = hex::decode(token).map_err(|_| MessageError::Page)?;
    let position: PagePosition = serde_json::from_slice(&bytes).map_err(|_| MessageError::Page)?;
    if position.version != 1
        || &position.endpoint != endpoint
        || position.before <= 0
        || position.before > position.high
    {
        return Err(MessageError::Page);
    }
    Ok(position)
}

impl Storage {
    /// Read one private Message as its original sender or recipient.
    ///
    /// # Errors
    /// Returns the same not-found error for missing and unauthorized IDs.
    pub async fn read_message(
        &self,
        scope: MessageScope<'_>,
        id: &str,
    ) -> Result<MessageRead, MessageError> {
        let mut tx = self.begin_ledger_read().await?.0;
        let result = async {
            let actor = current_message_source(&mut tx, scope).await?;
            reject_changed_source(scope, &actor)?;
            let now = transaction_time_ms(&mut tx).await?;
            let row = if let Some(reference) = azami_formation::ShortReference::parse(id) {
                read_short_message(&mut tx, reference, &actor.endpoint, now).await?
            } else {
                let command = id.strip_prefix("message:").ok_or(MessageError::NotFound)?;
                let sql = format!(
                    "{MESSAGE_VIEW} WHERE m.command_id = $2 AND
                     ((m.recipient_team = $3 AND m.recipient_member = $4) OR (m.source_team = $3 AND m.source_member = $4))"
                );
                query!(&mut tx, |conn| {
                    sqlx::query_as::<_, ReadRow>(sqlx::AssertSqlSafe(sql.as_str()))
                        .bind(now).bind(command).bind(&actor.endpoint.team.0).bind(&actor.endpoint.member.0)
                        .fetch_optional(conn)
                })?.ok_or(MessageError::NotFound)?
            };
            Ok::<_, MessageError>((row, actor, now))
        }.await;
        tx.complete(result.is_ok()).await?;
        let (row, actor, now) = result?;
        (scope.confirm_live)(&actor)?;
        row.into_message(now)
    }

    /// Read one received page under current verified Member authority.
    ///
    /// # Errors
    /// Returns an authority, paging or storage error without exposing an inbox.
    pub async fn message_inbox(
        &self,
        scope: MessageScope<'_>,
        cursor: Option<&str>,
        limit: Option<u32>,
    ) -> Result<MessagePage, MessageError> {
        let mut tx = self.begin_ledger_read().await?.0;
        let result = async {
            let actor = current_message_source(&mut tx, scope).await?;
            let limit = i64::from(limit.unwrap_or(20));
            if !(1..=50).contains(&limit) {
                return Err(MessageError::Page);
            }
            let position = cursor
                .map(|token| parse_position(token, &actor.endpoint))
                .transpose()?;
            (scope.confirm_live)(&actor)?;
            let now = transaction_time_ms(&mut tx).await?;
            let (high, before) = position.map_or((i64::MAX, i64::MAX), |position| {
                (position.high, position.before)
            });
            let sql = format!(
                "{MESSAGE_VIEW} WHERE m.recipient_team = $2 AND m.recipient_member = $3
                 AND m.sequence <= $4 AND m.sequence < $5 ORDER BY m.sequence DESC LIMIT $6"
            );
            let mut rows = query!(&mut tx, |conn| {
                sqlx::query_as::<_, ReadRow>(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(now)
                    .bind(&actor.endpoint.team.0)
                    .bind(&actor.endpoint.member.0)
                    .bind(high)
                    .bind(before)
                    .bind(limit + 1)
                    .fetch_all(conn)
            })?;
            let next = if rows.len() > limit as usize {
                rows.pop();
                let token = PagePosition {
                    version: 1,
                    endpoint: actor.endpoint.clone(),
                    high: high.min(rows[0].sequence),
                    before: rows.last().expect("nonempty page").sequence,
                };
                Some(hex::encode(encode(&token)?))
            } else {
                None
            };
            let messages = rows
                .into_iter()
                .map(|row| row.into_message(now))
                .collect::<Result<_, _>>()?;
            Ok::<_, MessageError>((MessagePage { messages, next }, actor))
        }
        .await;
        tx.complete(result.is_ok()).await?;
        let (page, actor) = result?;
        (scope.confirm_live)(&actor)?;
        Ok(page)
    }

    /// Seal one bounded batch of expired preparations and purge expired bodies.
    ///
    /// # Errors
    /// Returns a storage error. Expiry commits before live notice reconciliation,
    /// so a failed reconciliation never undoes a completed expiry batch.
    pub async fn sweep_messages(&self) -> Result<(u64, u64), MessageError> {
        self.sweep_messages_with_notices()
            .await
            .map(|(counts, _)| counts)
    }

    /// Sweep expired Messages and return the direct delivery recipients to wake.
    ///
    /// # Errors
    /// Returns a Storage error if the sweep cannot commit.
    pub async fn sweep_messages_dispatching(
        &self,
        mut dispatch: impl FnMut(Vec<MessageEndpoint>) + Send,
    ) -> Result<(u64, u64), MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let mut senders = message_notices::expire(&mut tx, now, CLEANUP_BATCH).await?;
            direct::notice_expired_messages(&mut tx, now, CLEANUP_BATCH, &mut senders).await?;
            let sealed = execute!(&mut tx, |conn| {
                sqlx::query(
                    "DELETE FROM azami_message_preparations WHERE command_id IN
                    (SELECT command_id FROM azami_message_preparations WHERE deadline_ms <= $1
                     ORDER BY deadline_ms, command_id LIMIT $2)",
                )
                .bind(now)
                .bind(CLEANUP_BATCH)
                .execute(conn)
            })?;
            let refund = format!(
                "WITH batch AS ({MESSAGE_SWEEP_BATCH}), expired AS (
                     SELECT m.recipient_team, m.recipient_member, CAST(length(b.body) AS BIGINT) AS bytes
                     FROM batch JOIN azami_messages m ON m.sequence = batch.sequence
                     JOIN azami_message_bodies b ON b.sequence = batch.sequence
                 ), refunds(team, member, bytes) AS (
                     SELECT recipient_team, recipient_member, SUM(bytes)
                     FROM expired GROUP BY recipient_team, recipient_member
                     UNION ALL
                     SELECT '', '', SUM(bytes) FROM expired HAVING COUNT(*) > 0
                 )
                 UPDATE azami_message_body_usage AS usage
                 SET bytes = usage.bytes - refunds.bytes FROM refunds
                 WHERE usage.team = refunds.team AND usage.member = refunds.member
                   AND NOT EXISTS (
                       SELECT 1 FROM refunds r LEFT JOIN azami_message_body_usage u
                       ON u.team = r.team AND u.member = r.member
                       WHERE u.bytes IS NULL OR u.bytes < r.bytes
                   )"
            );
            let refunded = execute!(&mut tx, |conn| {
                sqlx::query(sqlx::AssertSqlSafe(refund.as_str()))
                    .bind(now)
                    .bind(CLEANUP_BATCH)
                    .execute(conn)
            })?;
            let delete = format!(
                "DELETE FROM azami_message_bodies WHERE sequence IN ({MESSAGE_SWEEP_BATCH})"
            );
            let expired = execute!(&mut tx, |conn| {
                sqlx::query(sqlx::AssertSqlSafe(delete.as_str()))
                    .bind(now)
                    .bind(CLEANUP_BATCH)
                    .execute(conn)
            })?;
            // The UPDATE either refunds all matching counters or none.
            // A nonempty batch without refunds must leave the bodies intact.
            if (refunded == 0) != (expired == 0) {
                return Err(MessageError::Storage);
            }
            let mark = format!(
                "UPDATE azami_messages SET body_swept = 1 WHERE sequence IN ({MESSAGE_SWEEP_BATCH})"
            );
            execute!(&mut tx, |conn| {
                sqlx::query(sqlx::AssertSqlSafe(mark.as_str()))
                    .bind(now)
                    .bind(CLEANUP_BATCH)
                    .execute(conn)
            })?;
            Ok(((sealed, expired), senders))
        }
        .await;
        let (expired, senders) = finish(tx, result, false).await?;
        dispatch(senders);
        message_notices::sweep(self, &mut dispatch).await?;
        Ok(expired)
    }

    /// Sweep expired Messages and collect their notification recipients.
    ///
    /// # Errors
    /// Returns a storage error if the sweep fails.
    pub async fn sweep_messages_with_notices(
        &self,
    ) -> Result<((u64, u64), Vec<MessageEndpoint>), MessageError> {
        let mut senders = Vec::new();
        let counts = self
            .sweep_messages_dispatching(|batch| senders.extend(batch))
            .await?;
        Ok((counts, senders))
    }
}

// The distinct prefix leaves caller-authored commands and short references intact.
fn formation_notice_command(seating_command: &str, member: &MemberId) -> String {
    notice_command("formation-notice:", seating_command, member)
}

fn closing_notice_command(command: &str, member: &MemberId) -> String {
    notice_command(direct::CLOSING_NOTICE_COMMAND_PREFIX, command, member)
}

fn notice_command(prefix: &str, command: &str, member: &MemberId) -> String {
    let mut digest = Sha256::new();
    digest.update((command.len() as u64).to_be_bytes());
    digest.update(command.as_bytes());
    digest.update(member.0.as_bytes());
    format!("{prefix}{}", hex::encode(digest.finalize()))
}

pub(super) async fn try_formation_notices(
    tx: &mut LedgerWriteTx,
    seating_command: &str,
    run: &Run,
    mut messages: std::collections::HashMap<MemberId, String>,
) -> Result<(), LedgerError> {
    let (Some(owner), Some(team_name)) = (run.operator_id(), run.name()) else {
        return Ok(());
    };
    for role in run.effective_roles() {
        let Some(member) = run.occupant(&role.id) else {
            continue;
        };
        let (Some(body), Some(binding)) = (messages.remove(member), run.seat_binding(member))
        else {
            continue;
        };
        let endpoint = MessageEndpoint {
            team: run.id().clone(),
            member: member.clone(),
        };
        let command = formation_notice_command(seating_command, &endpoint.member);
        try_formation_notice(
            tx,
            &command,
            (owner, team_name),
            (&endpoint, binding),
            &body,
            None,
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn try_closing_notices(
    tx: &mut LedgerWriteTx,
    command: &str,
    run: &Run,
    body: &str,
) -> Result<super::ClosingNoticeDetails, LedgerError> {
    let mut details = super::ClosingNoticeDetails::default();
    let (Some(owner), Some(name)) = (run.operator_id(), run.name()) else {
        return Ok(details);
    };
    let mut roles = run
        .effective_roles()
        .filter_map(|role| {
            run.occupant(&role.id)
                .map(|member| (member.clone(), role.id.0.clone()))
        })
        .collect::<std::collections::HashMap<_, _>>();
    for seat in super::enrolled_seats::current_team_seats(&mut tx.0, run.id()).await? {
        let binding = seat.binding();
        let window = seat.window_id.filter(|window| {
            !window.is_empty() && !binding.session_id.is_empty() && window != &binding.session_id
        });
        let target = direct::ClosingNoticeTarget {
            node_id: binding.node_id.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
            window_id: window,
            placement_event_id: seat.placement_event_id,
        };
        let intent = serde_json::to_string(&target).map_err(|_| LedgerError::InvalidEvent)?;
        let endpoint = MessageEndpoint {
            team: run.id().clone(),
            member: MemberId(seat.member_id),
        };
        let command = closing_notice_command(command, &endpoint.member);
        let role = roles
            .remove(&endpoint.member)
            .ok_or(LedgerError::InvalidEvent)?;
        let registered = try_formation_notice(
            tx,
            &command,
            (owner, name),
            (&endpoint, &binding),
            body,
            Some(&intent),
        )
        .await?;
        if !registered {
            details.capacity.push(role);
        } else if target.window_id.is_none() {
            details.no_window.push(role);
        } else {
            details.pending.push(role);
        }
    }
    details.no_window.extend(roles.into_values());
    details.pending.sort();
    details.no_window.sort();
    details.capacity.sort();
    Ok(details)
}

async fn try_formation_notice(
    tx: &mut LedgerWriteTx,
    command: &str,
    (owner, team_name): (&str, &TeamName),
    (endpoint, binding): (&MessageEndpoint, &SeatBinding),
    body: &str,
    closing_destination: Option<&str>,
) -> Result<bool, LedgerError> {
    message_savepoint(tx, "SAVEPOINT formation_notice")
        .await
        .map_err(|_| LedgerError::Write)?;
    let outcome = write_formation_notice(
        tx,
        command,
        (owner, team_name),
        (endpoint, binding),
        body,
        closing_destination.unwrap_or("{}"),
    )
    .await;
    let registered = outcome.is_ok();
    if let Err(error) = outcome {
        if closing_destination.is_some() && error != MessageError::Capacity {
            return Err(LedgerError::Write);
        }
        tracing::debug!(%error, "Formation Message could not be registered");
        message_savepoint(tx, "ROLLBACK TO SAVEPOINT formation_notice")
            .await
            .map_err(|_| LedgerError::Write)?;
    }
    message_savepoint(tx, "RELEASE SAVEPOINT formation_notice")
        .await
        .map_err(|_| LedgerError::Write)?;
    Ok(registered)
}

async fn write_formation_notice(
    tx: &mut LedgerWriteTx,
    command: &str,
    (owner, team_name): (&str, &TeamName),
    (endpoint, binding): (&MessageEndpoint, &SeatBinding),
    body: &str,
    intent: &str,
) -> Result<(), MessageError> {
    let actor = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    validate_message_body(body.as_bytes())?;
    let now = database_time_ms(tx).await?;
    let event = NewLedgerEvent {
        event_id: message_id(command),
        occurred_at: now,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(command.into()),
        causation_id: None,
        event: RunEvent {
            run: endpoint.team.clone(),
            transition: RunTransition::RecordOperatorMessage {
                operator_id: owner.into(),
            },
        },
    };
    let sender = SenderColumns {
        team: "",
        member: "",
        operator: Some(owner),
    };
    let sequence = record_message(
        tx,
        &event,
        Some(&actor),
        MessageRecord {
            command,
            now,
            sender,
            recipient: endpoint,
            encoded: intent,
            body: body.as_bytes(),
            announcement: 0,
        },
    )
    .await?;
    direct::register(tx, sequence, command, endpoint).await?;
    message_notices::register(
        tx,
        command,
        message_notices::NoticeKind::Formation {
            id: &event.event_id,
            team_name: team_name.as_str(),
        },
        endpoint,
        binding.clone(),
        now,
    )
    .await?;
    Ok(())
}

impl Storage {
    /// Available only through a seating result that has already been authorized.
    pub async fn formation_notice_status(
        &self,
        seating_command: &str,
        recipient: &MemberId,
    ) -> String {
        self.notice_status(&formation_notice_command(seating_command, recipient))
            .await
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn closing_notice_status(&self, command: &str, recipient: &MemberId) -> String {
        self.notice_status(&closing_notice_command(command, recipient))
            .await
    }

    async fn notice_status(&self, command: &str) -> String {
        let result = async {
            let mut tx = self.begin_ledger_read().await?;
            let status = message_notices::state(&mut tx.0, command).await;
            tx.finish(status).await
        }
        .await;
        match result {
            Ok(MessageNotice::Pending { .. }) => "pending",
            Ok(MessageNotice::State(status)) => status,
            Ok(MessageNotice::Direct { compatibility, .. }) => compatibility,
            Err(_) => "unknown",
        }
        .to_owned()
    }
}
