use std::collections::HashSet;

#[cfg(any(test, feature = "test-fixtures"))]
use super::finish;
use super::{
    LedgerActor, LedgerConnection, LedgerError, LedgerTransaction, LedgerWriteTx, MessageEndpoint,
    MessageError, MessageNotice, MessageOutcome, MessagePlacement, MessageRecord, MessageScope,
    NewLedgerEvent, RunEvent, RunId, RunTransition, SeatBinding, SenderColumns, Sha256, Storage,
    check_new_ids, close_submission, database_time_ms, direct, encode, intent_digest, load_team,
    message_id, message_notices, message_savepoint, new_command_id, placement, preparation,
    record_message, recorded, recorded_range, reserve_preparation, source, validate_message_body,
};
#[cfg(any(test, feature = "test-fixtures"))]
use azami_formation::SeatingActor;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

const ROOT: i32 = 1;
const CHILD: i32 = 2;
const CANDIDATE_LIMIT: usize = 64;
const RECIPIENT_LIMIT: usize = 32;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Sender {
    Member(MessagePlacement),
    Operator(String),
}

impl Sender {
    fn columns(&self) -> SenderColumns<'_> {
        match self {
            Self::Member(placement) => SenderColumns::member(&placement.endpoint),
            Self::Operator(operator) => SenderColumns {
                team: "",
                member: "",
                operator: Some(operator),
            },
        }
    }
}

/// Current announcement authority supplied by the server.
#[derive(Clone, Copy)]
pub enum AnnouncementScope<'a> {
    Member(MessageScope<'a>),
    #[cfg(any(test, feature = "test-fixtures"))]
    Operator(&'a str),
}

impl AnnouncementScope<'_> {
    async fn verify(self, tx: &mut LedgerTransaction) -> Result<(Sender, String), MessageError> {
        match self {
            Self::Member(scope) => {
                let (team, _, actor) = source(tx, scope).await?;
                let owner = coordinator_owner(&team, &actor.role)?.to_owned();
                Ok((Sender::Member(actor), owner))
            }
            #[cfg(any(test, feature = "test-fixtures"))]
            Self::Operator(operator) => {
                Ok((Sender::Operator(operator.to_owned()), operator.to_owned()))
            }
        }
    }

    fn confirm(self, actor: &Sender) -> Result<(), MessageError> {
        if let (Self::Member(scope), Sender::Member(placement)) = (self, actor) {
            (scope.confirm_live)(placement)?;
        }
        Ok(())
    }
}

/// Bounds and current seat evidence for a broadcast.
pub struct AnnouncementAudience<'a> {
    pub response_limit: usize,
    pub seat_absent: &'a (dyn Fn(&SeatBinding) -> bool + Sync),
}

/// Recorded Messages and their current notice states.
#[derive(Debug, PartialEq, Eq)]
pub struct AnnouncementReceipt {
    pub command_id: String,
    pub recipients: Vec<AnnouncementRecipient>,
    pub skipped_unseated_teams: Vec<String>,
}

/// A private Message's recipient and independent notice evidence.
#[derive(Debug, PartialEq, Eq)]
pub struct AnnouncementRecipient {
    pub endpoint: MessageEndpoint,
    pub notice: MessageNotice,
}

#[derive(Serialize, Deserialize)]
struct Intent {
    sender: Sender,
    digest: [u8; 32],
    recipients: Vec<MessagePlacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skipped_unseated_teams: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<String>,
}

fn decode(value: &str) -> Result<Intent, MessageError> {
    serde_json::from_str(value).map_err(|_| MessageError::Storage)
}

pub(super) fn coordinator_owner<'a>(
    team: &'a super::Run,
    role: &azami_formation::RoleId,
) -> Result<&'a str, MessageError> {
    if team.is_ended() || &team.start_facts().definition.coordinator != role {
        return Err(MessageError::Source);
    }
    team.operator_id().ok_or(MessageError::Source)
}

async fn active_candidates(
    tx: &mut LedgerTransaction,
    owner: &str,
) -> Result<Vec<String>, MessageError> {
    macro_rules! candidates_sql {
        ($owner:literal $(,)?) => {
            concat!(
                "SELECT run_id FROM azami_active_team_names WHERE operator_id = $1
        UNION
        SELECT started.run_id FROM azami_ledger_events started
        WHERE started.event_type = 'run_started_with_communication'
        AND ",
                $owner,
                " = $1
        AND NOT EXISTS (SELECT 1 FROM azami_ledger_events ended
            WHERE ended.run_id = started.run_id AND ended.event_type = 'run_ended')
        ORDER BY run_id LIMIT $2"
            )
        };
    }
    let limit = i64::try_from(CANDIDATE_LIMIT + 1).map_err(|_| MessageError::Storage)?;
    let teams: Vec<String> =
        match tx.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query_scalar(candidates_sql!(
                "json_extract(started.transition, '$.run_started_with_communication.operator_id')",
            ))
            .bind(owner)
            .bind(limit)
            .fetch_all(conn)
            .await,
            LedgerConnection::Postgres(conn) => sqlx::query_scalar(candidates_sql!(
                "started.transition::jsonb -> 'run_started_with_communication' ->> 'operator_id'",
            ))
            .bind(owner)
            .bind(limit)
            .fetch_all(conn)
            .await,
        }
        .map_err(|_| MessageError::Storage)?;
    if teams.len() > CANDIDATE_LIMIT {
        return Err(MessageError::AudienceLimit);
    }
    Ok(teams)
}

enum CoordinatorSeat {
    OutsideAudience,
    Vacant,
    Occupied(MessagePlacement, SeatBinding),
}

async fn coordinator(
    tx: &mut LedgerTransaction,
    team: &RunId,
    owner: &str,
) -> Result<CoordinatorSeat, MessageError> {
    let Some((state, history)) = load_team(tx, team).await? else {
        return Ok(CoordinatorSeat::OutsideAudience);
    };
    if state.is_ended() || state.operator_id() != Some(owner) {
        return Ok(CoordinatorSeat::OutsideAudience);
    }
    let role = &state.start_facts().definition.coordinator;
    let seat = state.occupant(role).and_then(|member| {
        placement(&state, &history, member).zip(state.seat_binding(member).cloned())
    });
    Ok(
        seat.map_or(CoordinatorSeat::Vacant, |(placement, binding)| {
            CoordinatorSeat::Occupied(placement, binding)
        }),
    )
}

async fn registered_nodes(
    tx: &mut LedgerTransaction,
    seats: impl Iterator<Item = &SeatBinding>,
) -> Result<std::collections::HashSet<String>, MessageError> {
    let nodes: std::collections::BTreeSet<_> = seats.map(|seat| &seat.node_id).collect();
    let nodes = encode(&nodes)?;
    macro_rules! nodes_sql {
        ($nodes:literal) => {
            concat!(
                "SELECT node_id FROM azami_worker_registrations
        WHERE worker_digest IS NOT NULL AND NOT revoked AND node_id IN (",
                $nodes,
                ")"
            )
        };
    }
    let registered: Vec<String> = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar(nodes_sql!("SELECT value FROM json_each($1)"))
                .bind(&nodes)
                .fetch_all(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar(nodes_sql!(
                "SELECT jsonb_array_elements_text($1::text::jsonb)"
            ))
            .bind(&nodes)
            .fetch_all(conn)
            .await
        }
    }
    .map_err(|_| MessageError::Storage)?;
    Ok(registered.into_iter().collect())
}

pub(super) async fn reserve(
    tx: &mut LedgerWriteTx,
    sender: Sender,
    owner: &str,
    sender_binding: Option<&SeatBinding>,
    body: [u8; 32],
    audience: AnnouncementAudience<'_>,
) -> Result<String, MessageError> {
    let candidates = active_candidates(&mut tx.0, owner).await?;
    let mut seats = Vec::new();
    let mut skipped_unseated_teams = Vec::new();
    for team in candidates {
        let team = RunId(team);
        if matches!(&sender, Sender::Member(actor) if actor.endpoint.team == team) {
            continue;
        }
        match coordinator(&mut tx.0, &team, owner).await? {
            CoordinatorSeat::Occupied(_, binding) if sender_binding == Some(&binding) => {}
            CoordinatorSeat::Occupied(_, binding) if (audience.seat_absent)(&binding) => {
                skipped_unseated_teams.push(team.0);
            }
            CoordinatorSeat::Occupied(placement, binding) => seats.push((placement, binding)),
            CoordinatorSeat::Vacant => skipped_unseated_teams.push(team.0),
            CoordinatorSeat::OutsideAudience => {}
        }
    }
    let registered = registered_nodes(&mut tx.0, seats.iter().map(|(_, seat)| seat)).await?;
    let recipients: Vec<_> = seats
        .into_iter()
        .filter_map(|(placement, seat)| registered.contains(&seat.node_id).then_some(placement))
        .collect();
    if recipients.is_empty() {
        return Err(MessageError::EmptyAudience(skipped_unseated_teams));
    }
    if recipients.len() > RECIPIENT_LIMIT {
        return Err(MessageError::AudienceLimit);
    }
    // Include framing and the generated 78-byte Command ID in the receipt.
    let response_size = recipients.iter().fold(96_usize, |bytes, recipient| {
        bytes
            .saturating_add(64)
            .saturating_add(recipient.endpoint.team.0.len())
            .saturating_add(recipient.endpoint.member.0.len())
    });
    let response_size = skipped_unseated_teams
        .iter()
        .fold(response_size, |bytes, team| {
            bytes.saturating_add(8).saturating_add(team.len())
        });
    if response_size > audience.response_limit {
        return Err(MessageError::AnnouncementResponseTooLarge);
    }
    let (id, _) = reserve_preparation(tx, sender.columns(), ROOT, |id| {
        encode(&Intent {
            digest: intent_digest(id, body),
            sender: sender.clone(),
            recipients,
            skipped_unseated_teams,
            children: Vec::new(),
        })
    })
    .await?;
    Ok(id)
}

pub(super) async fn verify_resume(
    tx: &mut LedgerWriteTx,
    sender: &Sender,
    command: &str,
    body: [u8; 32],
) -> Result<bool, MessageError> {
    let (kind, intent) = if let Some(row) = recorded(&mut tx.0, command).await? {
        (row.announcement, row.intent)
    } else {
        let row = preparation(&mut tx.0, command)
            .await?
            .ok_or(MessageError::OutcomeUnavailable)?;
        if row.deadline_ms <= database_time_ms(tx).await? {
            return Err(MessageError::OutcomeUnavailable);
        }
        (row.announcement, row.intent)
    };
    let saved_digest =
        matching_digest(kind, &intent, sender)?.ok_or(MessageError::OutcomeUnavailable)?;
    if saved_digest != intent_digest(command, body) {
        return Err(MessageError::Conflict);
    }
    Ok(kind == ROOT)
}

async fn receipt(
    tx: &mut LedgerTransaction,
    id: &str,
    intent: Intent,
) -> Result<AnnouncementReceipt, MessageError> {
    if intent.recipients.len() != intent.children.len() + 1 {
        return Err(MessageError::Storage);
    }
    let mut recipients = Vec::with_capacity(intent.recipients.len());
    for (placement, command) in intent
        .recipients
        .into_iter()
        .zip(std::iter::once(id).chain(intent.children.iter().map(String::as_str)))
    {
        recipients.push(AnnouncementRecipient {
            endpoint: placement.endpoint,
            notice: message_notices::state(tx, command).await?,
        });
    }
    Ok(AnnouncementReceipt {
        command_id: id.into(),
        recipients,
        skipped_unseated_teams: intent.skipped_unseated_teams,
    })
}

pub(super) async fn lookup_recorded(
    tx: &mut LedgerTransaction,
    sender: &Sender,
    row: super::StoredMessage,
) -> Result<MessageOutcome, MessageError> {
    if row.announcement == ROOT {
        let intent = decode(&row.intent)?;
        if &intent.sender == sender {
            return Ok(MessageOutcome::Announcement(
                receipt(tx, &row.command_id, intent).await?,
            ));
        }
    }
    Ok(MessageOutcome::Unavailable)
}

pub(super) fn matching_digest(
    kind: i32,
    encoded: &str,
    sender: &Sender,
) -> Result<Option<[u8; 32]>, MessageError> {
    Ok(match (kind, sender) {
        (0, Sender::Member(actor)) => {
            let intent = super::decode_intent(encoded)?;
            (&intent.source == actor).then_some(intent.digest)
        }
        (ROOT, sender) => {
            let intent = decode(encoded)?;
            (&intent.sender == sender).then_some(intent.digest)
        }
        _ => None,
    })
}

impl Storage {
    /// Reserve or renew an authenticated Operator's announcement.
    ///
    /// # Errors
    /// A failed reservation or failed proof issuance records no preparation.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn prepare_operator_announcement<T: Send, E: Send>(
        &self,
        operator: &str,
        command: Option<&str>,
        body: [u8; 32],
        audience: AnnouncementAudience<'_>,
        issue: impl FnOnce(String) -> Result<T, E> + Send,
    ) -> Result<Result<T, E>, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let sender = Sender::Operator(operator.into());
        let id = if let Some(command) = command {
            if !verify_resume(&mut tx, &sender, command, body).await? {
                return Err(MessageError::OutcomeUnavailable);
            }
            command.to_owned()
        } else {
            reserve(&mut tx, sender, operator, None, body, audience).await?
        };
        let issued = issue(id);
        tx.0.complete(issued.is_ok()).await?;
        Ok(issued)
    }

    /// Read an original Operator's announcement outcome without altering it.
    ///
    /// # Errors
    /// Returns a storage failure without writing.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn lookup_operator_announcement(
        &self,
        operator: &str,
        command: &str,
    ) -> Result<MessageOutcome, MessageError> {
        let mut tx = self.begin_ledger_read().await?.0;
        let sender = Sender::Operator(operator.into());
        let outcome = super::lookup_outcome(&mut tx, command, &sender).await;
        tx.complete(outcome.is_ok()).await?;
        let outcome = outcome?;
        if outcome != MessageOutcome::NotRecorded {
            return Ok(outcome);
        }
        let mut write = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let outcome = super::lookup_outcome(&mut write.0, command, &sender).await?;
            super::settle_lookup(&mut write, command, outcome).await
        }
        .await;
        finish(write, result, false).await
    }

    /// Consume admission under the writer fence and record the pinned audience.
    ///
    /// # Errors
    /// A confirmed refusal seals the preparation. An uncertain outcome requires lookup.
    pub async fn submit_announcement(
        &self,
        scope: AnnouncementScope<'_>,
        id: &str,
        body: &[u8],
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<AnnouncementReceipt, MessageError> {
        self.submit_announcement_with_expiry(scope, id, body, consume, async |tx, deadline| {
            Ok(database_time_ms(tx).await? >= deadline)
        })
        .await
    }

    /// Record an announcement for each recipient and deliver it once per window.
    ///
    /// # Errors
    /// Returns authority, validation or commit failures.
    pub async fn submit_direct_announcement(
        &self,
        scope: AnnouncementScope<'_>,
        id: &str,
        body: &[u8],
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
        legacy: &(dyn Fn(&SeatBinding) -> bool + Sync),
    ) -> Result<AnnouncementReceipt, MessageError> {
        self.submit_announcement_route(
            scope,
            id,
            body,
            consume,
            Some(legacy),
            async |tx, deadline| Ok(database_time_ms(tx).await? >= deadline),
        )
        .await
    }

    pub(super) async fn submit_announcement_with_expiry(
        &self,
        scope: AnnouncementScope<'_>,
        id: &str,
        body: &[u8],
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
        expired_after_recording: impl AsyncFnOnce(&mut LedgerWriteTx, i64) -> Result<bool, LedgerError>
        + Send,
    ) -> Result<AnnouncementReceipt, MessageError> {
        self.submit_announcement_route(scope, id, body, consume, None, expired_after_recording)
            .await
    }

    async fn submit_announcement_route(
        &self,
        scope: AnnouncementScope<'_>,
        id: &str,
        body: &[u8],
        consume: impl FnOnce() -> Result<(), LedgerError> + Send,
        legacy: Option<&(dyn Fn(&SeatBinding) -> bool + Sync)>,
        expired_after_recording: impl AsyncFnOnce(&mut LedgerWriteTx, i64) -> Result<bool, LedgerError>
        + Send,
    ) -> Result<AnnouncementReceipt, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut commit_guard = None;
        let result = async {
            let (sender, owner) = scope.verify(&mut tx.0).await?;
            consume()?;
            let digest = intent_digest(id, Sha256::digest(body).into());
            if let Some(row) = recorded(&mut tx.0, id).await? {
                if row.announcement != ROOT {
                    return Err(MessageError::OutcomeUnavailable);
                }
                let intent = decode(&row.intent)?;
                if intent.sender != sender {
                    return Err(MessageError::OutcomeUnavailable);
                }
                if intent.digest != digest {
                    return Err(MessageError::Conflict);
                }
                let recorded = receipt(&mut tx.0, id, intent).await?;
                scope.confirm(&sender)?;
                return Ok(Ok(recorded));
            }
            let Some(row) = preparation(&mut tx.0, id).await? else {
                if super::close_unrecorded(&mut tx, id).await? {
                    scope.confirm(&sender)?;
                    return Ok(Err(MessageError::NotRecorded));
                }
                return Err(MessageError::OutcomeUnavailable);
            };
            if row.announcement != ROOT {
                return Err(MessageError::OutcomeUnavailable);
            }
            let intent = decode(&row.intent)?;
            if intent.sender != sender {
                return Err(MessageError::OutcomeUnavailable);
            }
            if database_time_ms(&mut tx).await? >= row.deadline_ms {
                if super::close_unrecorded(&mut tx, id).await? {
                    scope.confirm(&sender)?;
                    return Ok(Err(MessageError::NotRecorded));
                }
                return Err(MessageError::OutcomeUnavailable);
            }
            if intent.digest != digest {
                return Err(MessageError::Conflict);
            }
            message_savepoint(&mut tx, "SAVEPOINT message_submission").await?;
            let recorded = write(
                &mut tx,
                scope,
                &owner,
                id,
                intent,
                body,
                row.deadline_ms,
                legacy,
            )
            .await;
            let recorded = match recorded {
                Ok(receipt) => match expired_after_recording(&mut tx, row.deadline_ms).await {
                    Ok(false) => Ok(receipt),
                    Ok(true) => Err(MessageError::AnnouncementExpired),
                    Err(error) => Err(error.into()),
                },
                error => error,
            };
            close_submission(&mut tx, id, recorded.is_err()).await?;
            if recorded.is_ok()
                && let (AnnouncementScope::Member(member), Sender::Member(actor)) = (scope, &sender)
                && member.commit_gate.is_some()
            {
                commit_guard = self.fence_message_commit(member, actor).await?;
            }
            Ok(recorded)
        }
        .await;
        self.finish_message_submission(tx, result, commit_guard, |receipt| {
            receipt
                .recipients
                .into_iter()
                .filter(|recipient| {
                    !matches!(recipient.notice, MessageNotice::State("not_registered"))
                })
                .map(|recipient| recipient.endpoint)
                .collect()
        })
        .await
    }
}

#[allow(clippy::too_many_arguments)]
async fn write(
    tx: &mut LedgerWriteTx,
    scope: AnnouncementScope<'_>,
    owner: &str,
    id: &str,
    mut intent: Intent,
    body: &[u8],
    deadline: i64,
    legacy: Option<&(dyn Fn(&SeatBinding) -> bool + Sync)>,
) -> Result<AnnouncementReceipt, MessageError> {
    let now = database_time_ms(tx).await?;
    if now >= deadline {
        return Err(MessageError::AnnouncementExpired);
    }
    validate_message_body(body)?;
    let mut seats = Vec::new();
    for pinned in &intent.recipients {
        let CoordinatorSeat::Occupied(placement, binding) =
            coordinator(&mut tx.0, &pinned.endpoint.team, owner).await?
        else {
            return Err(MessageError::DestinationChanged);
        };
        if &placement != pinned
            || matches!(scope, AnnouncementScope::Member(source) if source.binding == &binding)
        {
            return Err(MessageError::DestinationChanged);
        }
        let window = direct::window(tx, &pinned.endpoint).await?;
        let legacy_route = legacy.is_none_or(|legacy| legacy(&binding)) || window.is_none();
        seats.push((placement, binding, window, legacy_route));
    }
    let registered = registered_nodes(&mut tx.0, seats.iter().map(|(_, seat, _, _)| seat)).await?;
    if seats
        .iter()
        .any(|(_, seat, _, _)| !registered.contains(&seat.node_id))
    {
        return Err(MessageError::DestinationChanged);
    }
    let sender = intent.sender.columns();
    if recorded_range(tx.connection(), id).await?.is_some() {
        return Err(MessageError::Conflict);
    }
    for _ in 1..seats.len() {
        let child = new_command_id()?;
        if child == id || intent.children.contains(&child) {
            return Err(MessageError::Conflict);
        }
        intent.children.push(child);
    }
    if !intent.children.is_empty() {
        check_new_ids(&mut tx.0, &intent.children).await?;
    }
    let encoded = encode(&intent)?;
    let mut notified_bindings = HashSet::new();
    let mut notified_windows = HashSet::new();
    let mut recipients = Vec::with_capacity(seats.len());
    for ((placement, binding, window, legacy_route), (index, command)) in seats.into_iter().zip(
        std::iter::once(id)
            .chain(intent.children.iter().map(String::as_str))
            .enumerate(),
    ) {
        let endpoint = placement.endpoint;
        let (run, transition, ledger_actor, node, event_actor) = match (scope, &intent.sender) {
            (AnnouncementScope::Member(scope), Sender::Member(source)) => (
                source.endpoint.team.clone(),
                RunTransition::RecordMessage {
                    by: source.endpoint.member.clone(),
                },
                LedgerActor {
                    expected_placement_event: None,
                    member: Some(source.endpoint.member.clone()),
                    role: Some(source.role.clone()),
                    session_id: Some(scope.binding.session_id.clone()),
                },
                Some(scope.binding.node_id.clone()),
                None,
            ),
            #[cfg(any(test, feature = "test-fixtures"))]
            (AnnouncementScope::Operator(_), Sender::Operator(operator)) => (
                endpoint.team.clone(),
                RunTransition::RecordOperatorMessage {
                    operator_id: operator.clone(),
                },
                LedgerActor::default(),
                None,
                Some(SeatingActor::Operator {
                    operator_id: operator.clone(),
                }),
            ),
            _ => return Err(MessageError::Source),
        };
        let event = NewLedgerEvent {
            event_id: message_id(command),
            occurred_at: now,
            source_at: None,
            actor: ledger_actor,
            node_id: node,
            command_id: Some(command.into()),
            causation_id: (index != 0).then(|| message_id(id)),
            event: RunEvent { run, transition },
        };
        let sequence = record_message(
            tx,
            &event,
            event_actor.as_ref(),
            MessageRecord {
                command,
                now,
                sender,
                recipient: &endpoint,
                encoded: if index == 0 { &encoded } else { "{}" },
                body,
                announcement: if index == 0 { ROOT } else { CHILD },
            },
        )
        .await?;
        // Keep each inbox entry. Only the first recipient in the existing
        // audience order gets a delivery, including the legacy fallback row.
        let shared_binding = !notified_bindings.insert(binding.clone());
        let shared_window = window
            .is_some_and(|window| !notified_windows.insert((binding.node_id.clone(), window)));
        if shared_binding || shared_window {
            recipients.push(AnnouncementRecipient {
                endpoint,
                notice: MessageNotice::State("not_registered"),
            });
            continue;
        }
        let direct_notice = if legacy.is_some() {
            Some(direct::register(tx, sequence, command, &endpoint).await?)
        } else {
            None
        };
        let notice = if !legacy_route {
            direct_notice.expect("the direct route recorded a row")
        } else {
            message_notices::register(
                tx,
                command,
                message_notices::NoticeKind::Message(&event.event_id),
                &endpoint,
                binding,
                now,
            )
            .await?
        };
        recipients.push(AnnouncementRecipient { endpoint, notice });
    }
    scope.confirm(&intent.sender)?;
    Ok(AnnouncementReceipt {
        command_id: id.into(),
        recipients,
        skipped_unseated_teams: intent.skipped_unseated_teams,
    })
}
