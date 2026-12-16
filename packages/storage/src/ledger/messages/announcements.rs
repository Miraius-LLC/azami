use super::{
    LedgerActor, LedgerConnection, LedgerError, LedgerTransaction, LedgerWriteTx, MessageBodyError,
    MessageEndpoint, MessageError, MessageOutcome, MessagePlacement, MessageRecord, MessageScope,
    NewLedgerEvent, PREPARE_MS, RunEvent, RunId, RunTransition, SCHEMA_VERSION, SeatBinding,
    SenderColumns, Sha256, Storage, append, charge_body, check_sender_recipient_rate,
    database_time_ms, encode, finish, insert_message, intent_digest, load_team, message_id,
    message_notices, message_savepoint, placement, preparation, record_command_range, recorded,
    recorded_range, remove_preparation, require_active, source, transaction_time_ms, write_secrets,
};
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
    Operator(&'a str),
}

impl AnnouncementScope<'_> {
    async fn verify(self, tx: &mut LedgerTransaction) -> Result<Sender, MessageError> {
        match self {
            Self::Member(scope) => {
                let (team, _, actor) = source(tx, scope).await?;
                if actor.role != team.start_facts().definition.coordinator {
                    return Err(MessageError::Source);
                }
                Ok(Sender::Member(actor))
            }
            Self::Operator(operator) => Ok(Sender::Operator(operator.to_owned())),
        }
    }

    fn confirm(self, actor: &Sender) -> Result<(), MessageError> {
        if let (Self::Member(scope), Sender::Member(placement)) = (self, actor) {
            (scope.confirm_live)(placement)?;
        }
        Ok(())
    }
}

/// Recorded Messages and their current notice states.
#[derive(Debug, PartialEq, Eq)]
pub struct AnnouncementReceipt {
    pub recipients: Vec<AnnouncementRecipient>,
}

/// A private Message's recipient and independent notice evidence.
#[derive(Debug, PartialEq, Eq)]
pub struct AnnouncementRecipient {
    pub endpoint: MessageEndpoint,
    pub notice_state: &'static str,
}

#[derive(Serialize, Deserialize)]
struct Intent {
    sender: Sender,
    digest: [u8; 32],
    recipients: Vec<MessagePlacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<String>,
}

fn decode(value: &str) -> Result<Intent, MessageError> {
    serde_json::from_str(value).map_err(|_| MessageError::Storage)
}

async fn owner(tx: &mut LedgerTransaction, sender: &Sender) -> Result<String, MessageError> {
    match sender {
        Sender::Operator(operator) => Ok(operator.clone()),
        Sender::Member(actor) => {
            let (team, _) = load_team(tx, &actor.endpoint.team)
                .await?
                .ok_or(MessageError::Source)?;
            if team.is_ended() || team.start_facts().definition.coordinator != actor.role {
                return Err(MessageError::Source);
            }
            team.operator_id()
                .map(str::to_owned)
                .ok_or(MessageError::Source)
        }
    }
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

async fn coordinator(
    tx: &mut LedgerTransaction,
    team: &RunId,
    owner: &str,
) -> Result<Option<(MessagePlacement, SeatBinding)>, MessageError> {
    let Some((state, history)) = load_team(tx, team).await? else {
        return Ok(None);
    };
    if state.is_ended() || state.operator_id() != Some(owner) {
        return Ok(None);
    }
    let role = &state.start_facts().definition.coordinator;
    let Some(member) = state.occupant(role) else {
        return Ok(None);
    };
    Ok(placement(&state, &history, member).zip(state.seat_binding(member).cloned()))
}

async fn registered_nodes(
    tx: &mut LedgerTransaction,
    seats: &[(MessagePlacement, SeatBinding)],
) -> Result<std::collections::HashSet<String>, MessageError> {
    let nodes: std::collections::BTreeSet<_> =
        seats.iter().map(|(_, seat)| &seat.node_id).collect();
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

async fn unused_id(tx: &mut LedgerTransaction) -> Result<String, MessageError> {
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| MessageError::Storage)?;
    let id = format!("message-write-{}", hex::encode(random));
    if preparation(tx, &id).await?.is_some()
        || recorded_range(tx.connection(), &id).await?.is_some()
    {
        return Err(MessageError::Conflict);
    }
    Ok(id)
}

pub(super) async fn reserve_member(
    tx: &mut LedgerWriteTx,
    actor: MessagePlacement,
    body: [u8; 32],
    response_limit: usize,
) -> Result<String, MessageError> {
    reserve(tx, Sender::Member(actor), body, response_limit).await
}

async fn reserve(
    tx: &mut LedgerWriteTx,
    sender: Sender,
    body: [u8; 32],
    response_limit: usize,
) -> Result<String, MessageError> {
    let owner = owner(&mut tx.0, &sender).await?;
    let candidates = active_candidates(&mut tx.0, &owner).await?;
    let mut seats = Vec::new();
    for team in candidates {
        if let Some(seat) = coordinator(&mut tx.0, &RunId(team), &owner).await?
            && !matches!(&sender, Sender::Member(actor) if actor == &seat.0)
        {
            seats.push(seat);
        }
    }
    let registered = registered_nodes(&mut tx.0, &seats).await?;
    let recipients: Vec<_> = seats
        .into_iter()
        .filter_map(|(placement, seat)| registered.contains(&seat.node_id).then_some(placement))
        .collect();
    if recipients.is_empty() {
        return Err(MessageError::EmptyAudience);
    }
    if recipients.len() > RECIPIENT_LIMIT {
        return Err(MessageError::AudienceLimit);
    }
    // Allow room for tags, length prefixes, and the longest notice state.
    let response_size = recipients.iter().fold(16_usize, |bytes, recipient| {
        bytes
            .saturating_add(64)
            .saturating_add(recipient.endpoint.team.0.len())
            .saturating_add(recipient.endpoint.member.0.len())
    });
    if response_size > response_limit {
        return Err(MessageError::AnnouncementResponseTooLarge);
    }
    let source = sender.columns();
    let full = query!(tx, |conn| sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM azami_message_preparations LIMIT 1 OFFSET 4095)
        OR EXISTS (SELECT 1 FROM azami_message_preparations WHERE source_team = $1
            AND source_member = $2 AND source_operator IS NOT DISTINCT FROM $3 LIMIT 1 OFFSET 63)"
    )
    .bind(source.team)
    .bind(source.member)
    .bind(source.operator)
    .fetch_one(conn))?;
    if full {
        return Err(MessageError::Capacity);
    }
    let id = unused_id(&mut tx.0).await?;
    let deadline = database_time_ms(tx).await? + PREPARE_MS;
    let encoded = encode(&Intent {
        digest: intent_digest(&id, body),
        sender: sender.clone(),
        recipients,
        children: Vec::new(),
    })?;
    execute!(tx, |conn| {
        sqlx::query(
        "INSERT INTO azami_message_preparations
         (command_id, source_team, source_member, deadline_ms, intent, announcement, source_operator)
         VALUES ($1, $2, $3, $4, $5, $6, $7)"
    ).bind(&id).bind(source.team).bind(source.member).bind(deadline).bind(encoded)
        .bind(ROOT).bind(source.operator).execute(conn)
    })?;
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
    let saved_digest = match (kind, sender) {
        (0, Sender::Member(actor)) => {
            let intent = super::decode_intent(&intent)?;
            if &intent.source != actor {
                return Err(MessageError::OutcomeUnavailable);
            }
            intent.digest
        }
        (ROOT, sender) => {
            let intent = decode(&intent)?;
            if &intent.sender != sender {
                return Err(MessageError::OutcomeUnavailable);
            }
            intent.digest
        }
        _ => return Err(MessageError::OutcomeUnavailable),
    };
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
            notice_state: message_notices::state(tx, command).await?,
        });
    }
    Ok(AnnouncementReceipt { recipients })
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

pub(super) fn matches_preparation(
    row: &super::PreparationRow,
    sender: &Sender,
) -> Result<bool, MessageError> {
    Ok(row.announcement == ROOT && &decode(&row.intent)?.sender == sender)
}

impl Storage {
    /// Reserve or renew an authenticated Operator's announcement.
    ///
    /// # Errors
    /// A failed reservation or failed proof issuance records no preparation.
    pub async fn prepare_operator_announcement<T: Send, E: Send>(
        &self,
        operator: &str,
        command: Option<&str>,
        body: [u8; 32],
        response_limit: usize,
        issue: impl FnOnce(String) -> Result<T, E> + Send,
    ) -> Result<Result<T, E>, MessageError> {
        let mut tx = self.begin_ledger_write().await?;
        let sender = Sender::Operator(operator.into());
        let id = if let Some(command) = command {
            if !verify_resume(&mut tx, &sender, command, body).await? {
                return Err(MessageError::OutcomeUnavailable);
            }
            command.to_owned()
        } else {
            reserve(&mut tx, sender, body, response_limit).await?
        };
        let issued = issue(id);
        tx.0.complete(issued.is_ok()).await?;
        Ok(issued)
    }

    /// Read an original Operator's announcement outcome without altering it.
    ///
    /// # Errors
    /// Returns a storage failure without writing.
    pub async fn lookup_operator_announcement(
        &self,
        operator: &str,
        command: &str,
    ) -> Result<MessageOutcome, MessageError> {
        let mut tx = self.begin_ledger_read().await?.0;
        let sender = Sender::Operator(operator.into());
        let outcome = async {
            if let Some(row) = recorded(&mut tx, command).await? {
                return lookup_recorded(&mut tx, &sender, row).await;
            }
            if let Some(row) = preparation(&mut tx, command).await?
                && matches_preparation(&row, &sender)?
            {
                let remaining_ms = row.deadline_ms - transaction_time_ms(&mut tx).await?;
                if remaining_ms > 0 {
                    return Ok(MessageOutcome::Pending { remaining_ms });
                }
            }
            Ok(MessageOutcome::Unavailable)
        }
        .await;
        tx.complete(outcome.is_ok()).await?;
        outcome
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
        let mut tx = self.begin_ledger_write().await?;
        let result = async {
            let sender = scope.verify(&mut tx.0).await?;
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
            let row = preparation(&mut tx.0, id)
                .await?
                .ok_or(MessageError::OutcomeUnavailable)?;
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
            message_savepoint(&mut tx, "SAVEPOINT message_submission").await?;
            let recorded = write(&mut tx, scope, id, intent, body, row.deadline_ms).await;
            if recorded.is_err() {
                message_savepoint(&mut tx, "ROLLBACK TO SAVEPOINT message_submission")
                    .await
                    .map_err(|_| MessageError::CommitUnknown)?;
            }
            message_savepoint(&mut tx, "RELEASE SAVEPOINT message_submission")
                .await
                .map_err(|_| MessageError::CommitUnknown)?;
            remove_preparation(&mut tx, id)
                .await
                .map_err(|_| MessageError::CommitUnknown)?;
            Ok(recorded)
        }
        .await;
        finish(tx, result, true).await?
    }
}

async fn write(
    tx: &mut LedgerWriteTx,
    scope: AnnouncementScope<'_>,
    id: &str,
    mut intent: Intent,
    body: &[u8],
    deadline: i64,
) -> Result<AnnouncementReceipt, MessageError> {
    let now = database_time_ms(tx).await?;
    if now >= deadline {
        return Err(MessageError::AnnouncementExpired);
    }
    let text = std::str::from_utf8(body).map_err(|_| MessageError::Encoding)?;
    MessageBodyError::validate(text)?;
    if write_secrets::contains_secret(text) {
        return Err(MessageError::Secret);
    }
    let owner = owner(&mut tx.0, &intent.sender).await?;
    let mut seats = Vec::new();
    for pinned in &intent.recipients {
        let seat = coordinator(&mut tx.0, &pinned.endpoint.team, &owner)
            .await?
            .ok_or(MessageError::DestinationChanged)?;
        if &seat.0 != pinned {
            return Err(MessageError::DestinationChanged);
        }
        seats.push(seat);
    }
    let registered = registered_nodes(&mut tx.0, &seats).await?;
    if seats
        .iter()
        .any(|(_, seat)| !registered.contains(&seat.node_id))
    {
        return Err(MessageError::DestinationChanged);
    }
    let sender = intent.sender.columns();
    for (placement, _) in &seats {
        check_sender_recipient_rate(tx, sender, &placement.endpoint, now).await?;
    }
    if recorded_range(tx.connection(), id).await?.is_some() {
        return Err(MessageError::Conflict);
    }
    for _ in 1..seats.len() {
        let child = unused_id(&mut tx.0).await?;
        if child == id || intent.children.contains(&child) {
            return Err(MessageError::Conflict);
        }
        intent.children.push(child);
    }
    let encoded = encode(&intent)?;
    let mut notice_slots = message_notices::NoticeSlots::load(tx, now).await?;
    let mut recipients = Vec::with_capacity(seats.len());
    for ((placement, binding), (index, command)) in seats.into_iter().zip(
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
                    member: Some(source.endpoint.member.clone()),
                    role: Some(source.role.clone()),
                    session_id: Some(scope.binding.session_id.clone()),
                },
                Some(scope.binding.node_id.clone()),
                None,
            ),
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
        require_active(
            tx,
            super::super::transition_fields(&event.event.transition).0,
            SCHEMA_VERSION,
        )
        .await?;
        charge_body(
            tx,
            &endpoint,
            i64::try_from(body.len()).map_err(|_| MessageError::Storage)?,
        )
        .await?;
        let sequence = append(tx.connection(), &event, event_actor.as_ref(), None, None).await?;
        record_command_range(tx.connection(), command, &event.event.run, &[sequence]).await?;
        insert_message(
            tx,
            MessageRecord {
                sequence,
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
        let notice_state = message_notices::register_with_capacity(
            tx,
            command,
            &event.event_id,
            &endpoint,
            binding,
            now,
            notice_slots.take(&endpoint),
        )
        .await?;
        recipients.push(AnnouncementRecipient {
            endpoint,
            notice_state,
        });
    }
    scope.confirm(&intent.sender)?;
    if database_time_ms(tx).await? >= deadline {
        return Err(MessageError::AnnouncementExpired);
    }
    Ok(AnnouncementReceipt { recipients })
}
