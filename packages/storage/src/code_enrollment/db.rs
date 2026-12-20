use super::*;
use crate::{Pool, ledger::LedgerConnection};

macro_rules! sql {
    ($tx:expr, |$conn:ident| $query:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($conn) => $query.await,
            LedgerConnection::Postgres($conn) => $query.await,
        }
        .map_err(|_| LedgerError::Write)
    };
}

macro_rules! exec {
    ($tx:expr, |$conn:ident| $query:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($conn) => $query.await.map(|_| ()),
            LedgerConnection::Postgres($conn) => $query.await.map(|_| ()),
        }
        .map_err(|_| LedgerError::Write)
    };
}

macro_rules! attempts {
    ($where:literal) => {
        concat!("SELECT id, origin, start_id, source, code_key_id, requester_digest, state, expires_at_ms, record FROM azami_enrollment_attempts WHERE ", $where)
    };
}
type Stored = (
    String,
    String,
    String,
    String,
    Vec<u8>,
    Vec<u8>,
    i32,
    i64,
    String,
);

pub(crate) struct Control {
    pub authority: Option<Vec<u8>>,
    worker: Option<Vec<u8>>,
    pub recovery: i32,
    pub(super) code_key: Option<Vec<u8>>,
}

impl Control {
    pub(crate) fn authorizes(&self, digest: &Digest) -> bool {
        self.authority
            .as_ref()
            .is_some_and(|id| equal(id, &authority_id(digest)))
    }

    pub(crate) fn conflicts(&self, digest: &Digest) -> bool {
        self.authorizes(digest)
            || self
                .worker
                .as_ref()
                .is_some_and(|id| equal(id, &binding(b"static-worker", &[digest])))
    }
}

pub(crate) async fn control(tx: &mut LedgerWriteTx) -> Result<Control, LedgerError> {
    let (authority, worker, recovery, code_key) = sql!(tx, |conn| {
        sqlx::query_as(
        "SELECT authority, static_worker, recovery, code_key FROM azami_enrollment_control WHERE singleton = 1"
    ).fetch_one(conn)
    })?;
    Ok(Control {
        authority,
        worker,
        recovery,
        code_key,
    })
}

pub(super) async fn configure(
    tx: &mut LedgerWriteTx,
    authority: Option<&Digest>,
    legacy_client: Option<&Digest>,
    worker: Option<&Digest>,
    key: Option<&Digest>,
    recovery: bool,
) -> Result<(), LedgerError> {
    // Reservations include active credentials and pending candidates across origins.
    // Check even when the durable bootstrap and code-key configuration is unchanged.
    if let Some(legacy_client) = legacy_client
        && is_reserved(tx, legacy_client).await?
    {
        return Err(LedgerError::InvalidCommand);
    }
    let previous = control(tx).await?;
    if recovery {
        if previous.recovery == 0 {
            exec!(tx, |conn| sqlx::query(
                "UPDATE azami_enrollment_control SET recovery = 1 WHERE singleton = 1"
            )
            .execute(conn))?;
        }
        return Ok(());
    }
    if previous.recovery == 1 {
        return Err(LedgerError::InvalidCommand);
    }
    if previous.recovery == 2
        && (!authority.is_some_and(|digest| previous.authorizes(digest)) || worker.is_some())
    {
        return Err(LedgerError::InvalidCommand);
    }
    if authority.is_some() && authority == worker {
        return Err(LedgerError::InvalidCommand);
    }
    let authority_tag = authority.map(authority_id);
    let worker_tag = worker.map(|digest| binding(b"static-worker", &[digest]));
    let code_key_tag = key.map(key_id);
    if previous.recovery == 0
        && previous.authority.as_deref() == authority_tag.as_ref().map(|id| id.as_slice())
        && previous.worker.as_deref() == worker_tag.as_ref().map(|id| id.as_slice())
        && previous.code_key.as_deref() == code_key_tag.as_ref().map(|id| id.as_slice())
    {
        return Ok(());
    }
    for digest in [authority, worker].into_iter().flatten() {
        if is_reserved(tx, digest).await? || was_static(tx, digest).await? {
            return Err(LedgerError::InvalidCommand);
        }
    }
    if previous.code_key.is_some()
        && previous.code_key.as_deref() != code_key_tag.as_ref().map(|id| id.as_slice())
    {
        exec!(tx, |conn| sqlx::query(
            "DELETE FROM azami_enrollment_digests WHERE attempt_id IN
             (SELECT id FROM azami_enrollment_attempts WHERE state = 1)"
        )
        .execute(conn))?;
        exec!(tx, |conn| sqlx::query(
            "UPDATE azami_enrollment_attempts SET state = 6, code_index = NULL WHERE state = 1"
        )
        .execute(conn))?;
    }
    if authority_tag.as_ref().map(|id| id.as_slice()) != previous.authority.as_deref() {
        exec!(tx, |conn| sqlx::query(
            "DELETE FROM azami_enrollment_digests WHERE attempt_id IN
             (SELECT id FROM azami_enrollment_attempts WHERE state = 2)"
        )
        .execute(conn))?;
        exec!(tx, |conn| sqlx::query(
            "UPDATE azami_enrollment_attempts SET state = 5 WHERE state = 2"
        )
        .execute(conn))?;
    }
    exec!(tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_control SET authority = $1, static_worker = $2,
         code_key = $3, recovery = 0 WHERE singleton = 1"
    )
    .bind(authority_tag.as_ref().map(|id| id.as_slice()))
    .bind(worker_tag.as_ref().map(|id| id.as_slice()))
    .bind(code_key_tag.as_ref().map(|id| id.as_slice()))
    .execute(conn))?;
    Ok(())
}

pub(super) async fn reset(tx: &mut LedgerWriteTx, authority: &Digest) -> Result<bool, LedgerError> {
    let previous = control(tx).await?;
    if previous.recovery == 2 {
        return Ok(previous.authorizes(authority));
    }
    if previous.recovery != 1
        || previous.authorizes(authority)
        || is_reserved(tx, authority).await?
        || was_static(tx, authority).await?
    {
        return Ok(false);
    }
    exec!(tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_clients SET revoked = TRUE"
    )
    .execute(conn))?;
    exec!(tx, |conn| {
        sqlx::query(
        "UPDATE azami_worker_registrations SET revoked = TRUE, pairing_digest = NULL, worker_digest = NULL"
    ).execute(conn)
    })?;
    exec!(tx, |conn| sqlx::query(
        "DELETE FROM azami_enrollment_digests WHERE attempt_id IN
            (SELECT id FROM azami_enrollment_attempts WHERE state IN (1, 2))"
    )
    .execute(conn))?;
    exec!(tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_attempts SET code_index = NULL, state = 5 WHERE state IN (1, 2)"
    )
    .execute(conn))?;
    exec!(tx, |conn| sqlx::query(
        "DELETE FROM azami_enrollment_budget"
    )
    .execute(conn))?;
    for id in [previous.authority, previous.worker].into_iter().flatten() {
        exec!(tx, |conn| sqlx::query(
            "INSERT INTO azami_enrollment_retired_static (id) VALUES ($1) ON CONFLICT DO NOTHING"
        )
        .bind(id.as_slice())
        .execute(conn))?;
    }
    let id = authority_id(authority);
    exec!(tx, |conn| {
        sqlx::query(
        "UPDATE azami_enrollment_control SET authority = $1, static_worker = NULL, recovery = 2 WHERE singleton = 1"
    ).bind(id.as_slice()).execute(conn)
    })?;
    Ok(true)
}

pub(super) async fn authenticate_client(
    storage: &Storage,
    origin: &str,
    digest: &Digest,
) -> Result<Option<String>, LedgerError> {
    macro_rules! query {
        ($pool:expr) => {
            sqlx::query_scalar::<_, String>(
                "SELECT credential_id FROM azami_enrollment_clients
                 WHERE digest = $1 AND origin = $2 AND NOT revoked
                   AND (SELECT recovery FROM azami_enrollment_control WHERE singleton = 1) = 0"
            ).bind(digest.as_slice()).bind(origin).fetch_optional($pool).await
        };
    }
    match &storage.pool {
        Pool::Sqlite(pool) => query!(pool),
        Pool::Postgres(pool) => query!(pool),
    }
    .map_err(|_| LedgerError::Read)
}

pub(crate) async fn active_client_id(
    tx: &mut LedgerWriteTx,
    origin: &str,
    digest: &Digest,
) -> Result<Option<String>, LedgerError> {
    sql!(tx, |conn| sqlx::query_scalar::<_, String>(
        "SELECT credential_id FROM azami_enrollment_clients
         WHERE digest = $1 AND origin = $2 AND NOT revoked"
    )
    .bind(digest.as_slice())
    .bind(origin)
    .fetch_optional(conn))
}

pub(super) async fn client_is_active(
    tx: &mut LedgerWriteTx,
    origin: &str,
    id: &str,
) -> Result<bool, LedgerError> {
    sql!(tx, |conn| sqlx::query_scalar::<_, bool>(
        "SELECT NOT revoked FROM azami_enrollment_clients WHERE origin = $1 AND credential_id = $2"
    )
    .bind(origin)
    .bind(id)
    .fetch_optional(conn))
    .map(|active| active == Some(true))
}

pub(super) async fn client_status(
    storage: &Storage,
    origin: &str,
    id: &str,
) -> Result<ClientStatus, LedgerError> {
    macro_rules! query {
        ($pool:expr) => {
            sqlx::query_scalar::<_, bool>(
                "SELECT revoked FROM azami_enrollment_clients WHERE origin = $1 AND credential_id = $2"
            ).bind(origin).bind(id).fetch_optional($pool).await
        };
    }
    let status = match &storage.pool {
        Pool::Sqlite(pool) => query!(pool),
        Pool::Postgres(pool) => query!(pool),
    }
    .map_err(|_| LedgerError::Read)?;
    Ok(match status {
        Some(false) => ClientStatus::Active,
        Some(true) => ClientStatus::Revoked,
        None => ClientStatus::Unknown,
    })
}

pub(super) async fn revoke_client(
    tx: &mut LedgerWriteTx,
    origin: &str,
    id: &str,
) -> Result<bool, LedgerError> {
    let changed = sql!(tx, |conn| sqlx::query_scalar::<_, String>(
        "UPDATE azami_enrollment_clients SET revoked = TRUE
         WHERE origin = $1 AND credential_id = $2 AND NOT revoked RETURNING credential_id"
    )
    .bind(origin)
    .bind(id)
    .fetch_optional(conn))?;
    Ok(changed.is_some())
}

pub(super) async fn expire(
    tx: &mut LedgerWriteTx,
    now: i64,
    key_id: &Digest,
) -> Result<(), LedgerError> {
    exec!(tx, |conn| sqlx::query(
        "DELETE FROM azami_enrollment_digests WHERE attempt_id IN
         (SELECT id FROM azami_enrollment_attempts WHERE
          (state IN (1, 2) AND expires_at_ms <= $1) OR (state = 1 AND code_key_id <> $2))"
    )
    .bind(now)
    .bind(key_id.as_slice())
    .execute(conn))?;
    exec!(tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_attempts SET state = 6, code_index = NULL WHERE
          (state IN (1, 2) AND expires_at_ms <= $1) OR (state = 1 AND code_key_id <> $2)"
    )
    .bind(now)
    .bind(key_id.as_slice())
    .execute(conn))?;
    exec!(tx, |conn| sqlx::query(
        "DELETE FROM azami_enrollment_budget WHERE occurred_at_ms <= $1"
    )
    .bind(now - PENDING_WINDOW)
    .execute(conn))?;
    Ok(())
}

pub(super) async fn lookup(
    tx: &mut LedgerWriteTx,
    origin: &str,
    lookup: Lookup<'_>,
) -> Result<Option<Row>, LedgerError> {
    let (query, value) = match lookup {
        Lookup::Attempt(id) => (attempts!("origin = $1 AND id = $2"), id),
        Lookup::Start(id) => (attempts!("origin = $1 AND start_id = $2"), id),
    };
    let row: Option<Stored> = sql!(tx, |conn| sqlx::query_as(query)
        .bind(origin)
        .bind(value)
        .fetch_optional(conn))?;
    row.map(decode).transpose()
}

pub(super) async fn lookup_code(
    tx: &mut LedgerWriteTx,
    index: &Digest,
) -> Result<Option<Row>, LedgerError> {
    let query = attempts!("code_index = $1");
    let row: Option<Stored> = sql!(tx, |conn| sqlx::query_as(query)
        .bind(index.as_slice())
        .fetch_optional(conn))?;
    row.map(decode).transpose()
}

fn decode(
    (id, origin, start_id, source, key_id, requester, state, deadline, record): Stored,
) -> Result<Row, LedgerError> {
    Ok(Row {
        id,
        origin,
        start_id,
        source,
        key_id,
        requester,
        state: State::from_db(state)?,
        deadline,
        record: serde_json::from_str(&record).map_err(|_| LedgerError::InvalidEvent)?,
    })
}

pub(super) async fn insert(
    tx: &mut LedgerWriteTx,
    row: &Row,
    index: &Digest,
) -> Result<(), LedgerError> {
    let record = serde_json::to_string(&row.record).map_err(|_| LedgerError::InvalidEvent)?;
    exec!(tx, |conn| {
        sqlx::query(
        "INSERT INTO azami_enrollment_attempts
         (id, origin, start_id, source, replacement_node, code_key_id, code_index, requester_digest, state, expires_at_ms, record)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)"
    ).bind(&row.id).bind(&row.origin).bind(&row.start_id).bind(&row.source)
      .bind(row.record.replacement.as_deref()).bind(&row.key_id).bind(index.as_slice())
      .bind(&row.requester).bind(row.state as i32).bind(row.deadline).bind(&record).execute(conn)
    })?;
    Ok(())
}

pub(super) async fn save(
    tx: &mut LedgerWriteTx,
    row: &Row,
    consume: bool,
) -> Result<(), LedgerError> {
    let record = serde_json::to_string(&row.record).map_err(|_| LedgerError::InvalidEvent)?;
    exec!(tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_attempts SET state = $1, expires_at_ms = $2, record = $3,
         code_index = CASE WHEN $4 THEN NULL ELSE code_index END WHERE id = $5"
    )
    .bind(row.state as i32)
    .bind(row.deadline)
    .bind(&record)
    .bind(consume)
    .bind(&row.id)
    .execute(conn))?;
    Ok(())
}

pub(super) async fn close(tx: &mut LedgerWriteTx, row: &Row) -> Result<(), LedgerError> {
    exec!(tx, |conn| sqlx::query(
        "DELETE FROM azami_enrollment_digests WHERE attempt_id = $1"
    )
    .bind(&row.id)
    .execute(conn))?;
    save(tx, row, true).await
}

pub(crate) async fn cancel_worker_replacements(
    tx: &mut LedgerWriteTx,
    node: &str,
) -> Result<(), LedgerError> {
    exec!(tx, |conn| {
        sqlx::query(
        "DELETE FROM azami_enrollment_digests WHERE attempt_id IN
         (SELECT id FROM azami_enrollment_attempts WHERE replacement_node = $1 AND state IN (1, 2))"
    ).bind(node).execute(conn)
    })?;
    exec!(tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_attempts SET state = 5, code_index = NULL
         WHERE replacement_node = $1 AND state IN (1, 2)"
    )
    .bind(node)
    .execute(conn))?;
    Ok(())
}

pub(super) async fn pending_replacement(
    tx: &mut LedgerWriteTx,
    origin: &str,
    node: &str,
) -> Result<bool, LedgerError> {
    let id = sql!(tx, |conn| {
        sqlx::query_scalar::<_, String>(
        "SELECT id FROM azami_enrollment_attempts WHERE origin = $1 AND replacement_node = $2 AND state IN (1, 2) LIMIT 1"
    ).bind(origin).bind(node).fetch_optional(conn)
    })?;
    Ok(id.is_some())
}

pub(crate) async fn was_static(
    tx: &mut LedgerWriteTx,
    digest: &Digest,
) -> Result<bool, LedgerError> {
    let operator = authority_id(digest);
    let worker = binding(b"static-worker", &[digest]);
    let row = sql!(tx, |conn| sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT id FROM azami_enrollment_retired_static WHERE id IN ($1, $2) LIMIT 1"
    )
    .bind(operator.as_slice())
    .bind(worker.as_slice())
    .fetch_optional(conn))?;
    Ok(row.is_some())
}

pub(crate) async fn is_reserved(
    tx: &mut LedgerWriteTx,
    digest: &Digest,
) -> Result<bool, LedgerError> {
    let result = sql!(tx, |conn| sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT digest FROM azami_enrollment_digests WHERE digest = $1"
    )
    .bind(digest.as_slice())
    .fetch_optional(conn))?;
    Ok(result.is_some())
}

pub(crate) async fn reserve(
    tx: &mut LedgerWriteTx,
    digest: &Digest,
    attempt: Option<&str>,
) -> Result<(), LedgerError> {
    exec!(tx, |conn| sqlx::query(
        "INSERT INTO azami_enrollment_digests (digest, attempt_id) VALUES ($1, $2)"
    )
    .bind(digest.as_slice())
    .bind(attempt)
    .execute(conn))?;
    Ok(())
}

pub(super) async fn worker_digest(
    tx: &mut LedgerWriteTx,
    origin: &str,
    node: &str,
) -> Result<Option<Digest>, LedgerError> {
    let row = sql!(tx, |conn| sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT worker_digest FROM azami_worker_registrations
         WHERE origin = $1 AND node_id = $2 AND worker_digest IS NOT NULL AND NOT revoked"
    )
    .bind(origin)
    .bind(node)
    .fetch_optional(conn))?;
    row.map(|digest| digest.try_into().map_err(|_| LedgerError::InvalidEvent))
        .transpose()
}

pub(super) async fn activate(
    tx: &mut LedgerWriteTx,
    row: &Row,
    candidate: &Candidate,
    digest: &Digest,
) -> Result<(), LedgerError> {
    match candidate.scope {
        Scope::Client => {
            exec!(tx, |conn| {
                sqlx::query(
                "INSERT INTO azami_enrollment_clients (credential_id, origin, digest) VALUES ($1, $2, $3)"
            ).bind(&candidate.credential_id).bind(&row.origin).bind(digest.as_slice()).execute(conn)
            })?;
        }
        Scope::Worker => {
            let node = candidate
                .node_id
                .as_deref()
                .ok_or(LedgerError::InvalidEvent)?;
            if row.record.replacement.is_some() {
                exec!(tx, |conn| {
                    sqlx::query(
                    "UPDATE azami_worker_registrations SET worker_digest = $1, pairing_digest = NULL WHERE origin = $2 AND node_id = $3"
                ).bind(digest.as_slice()).bind(&row.origin).bind(node).execute(conn)
                })?;
            } else {
                exec!(tx, |conn| {
                    sqlx::query(
                    "INSERT INTO azami_worker_registrations (node_id, origin, worker_digest, pairing_expires_at_ms) VALUES ($1, $2, $3, 0)"
                ).bind(node).bind(&row.origin).bind(digest.as_slice()).execute(conn)
                })?;
            }
        }
    }
    Ok(())
}

pub(super) async fn capacity(
    tx: &mut LedgerWriteTx,
    state: State,
    source: Option<&str>,
    now: i64,
) -> Result<Option<u64>, LedgerError> {
    let active = sql!(tx, |conn| {
        sqlx::query_as::<_, (String, i64)>(
        "SELECT source, expires_at_ms FROM azami_enrollment_attempts WHERE state = $1 ORDER BY expires_at_ms"
    ).bind(state as i32).fetch_all(conn)
    })?;
    let ceiling = if state == State::Pending { 48 } else { 16 };
    let global = (active.len() >= ceiling).then(|| active[active.len() - ceiling].1);
    let local = source.and_then(|source| {
        let matching: Vec<_> = active.iter().filter(|(peer, _)| peer == source).collect();
        (matching.len() >= 4).then(|| matching[matching.len() - 4].1)
    });
    Ok(global
        .into_iter()
        .chain(local)
        .max()
        .map(|deadline| delay(now, deadline)))
}

#[derive(Clone, Copy)]
pub(super) enum Budget {
    Start,
    Review,
    Lookup,
    Poll,
    Recover,
}
impl Budget {
    fn limits(self) -> (&'static str, i64, usize, Option<usize>) {
        match self {
            Self::Start => ("start", MINUTE, 3, Some(30)),
            Self::Review => ("review", MINUTE, 10, Some(60)),
            Self::Lookup => ("failed-lookup", PENDING_WINDOW, 5, Some(30)),
            Self::Poll => ("poll", MINUTE, 30, Some(240)),
            Self::Recover => ("recover", MINUTE, 12, None),
        }
    }
}

pub(super) async fn budget_delay(
    tx: &mut LedgerWriteTx,
    kind: Budget,
    subject: &str,
    now: i64,
) -> Result<Option<u64>, LedgerError> {
    let (kind, period, local, global) = kind.limits();
    let entries = sql!(tx, |conn| sqlx::query_as::<_, (String, i64)>(
        "SELECT subject, occurred_at_ms FROM azami_enrollment_budget
         WHERE kind = $1 AND occurred_at_ms > $2 ORDER BY occurred_at_ms"
    )
    .bind(kind)
    .bind(now - period)
    .fetch_all(conn))?;
    let matching: Vec<_> = entries.iter().filter(|(id, _)| id == subject).collect();
    let local = (matching.len() >= local).then(|| matching[matching.len() - local].1);
    let global = global
        .filter(|cap| entries.len() >= *cap)
        .map(|cap| entries[entries.len() - cap].1);
    Ok(local
        .into_iter()
        .chain(global)
        .max()
        .map(|first| delay(now, first + period)))
}

pub(super) async fn budget(
    tx: &mut LedgerWriteTx,
    kind: Budget,
    subject: &str,
    now: i64,
) -> Result<Option<u64>, LedgerError> {
    let delay = budget_delay(tx, kind, subject, now).await?;
    if delay.is_none() {
        exec!(tx, |conn| {
            sqlx::query(
            "INSERT INTO azami_enrollment_budget (kind, subject, occurred_at_ms) VALUES ($1, $2, $3)"
        ).bind(kind.limits().0).bind(subject).bind(now).execute(conn)
        })?;
    }
    Ok(delay)
}

fn delay(now: i64, deadline: i64) -> u64 {
    deadline.saturating_sub(now).max(1) as u64
}

#[cfg(test)]
pub(super) async fn set_fixture_deadline(storage: &Storage, attempt_id: &str, expires_at_ms: i64) {
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let result = exec!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_enrollment_attempts SET expires_at_ms = $2 WHERE id = $1"
    )
    .bind(attempt_id)
    .bind(expires_at_ms)
    .execute(conn));
    tx.finish(result).await.unwrap();
}

#[cfg(test)]
pub(super) async fn clear_review_fixture_budget(storage: &Storage, credential: &Digest) {
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let subject = hex::encode(authority_id(credential));
    exec!(&mut tx, |conn| sqlx::query(
        "DELETE FROM azami_enrollment_budget WHERE subject = $1"
    )
    .bind(&subject)
    .execute(conn))
    .unwrap();
    tx.commit_confirmed().await.unwrap();
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) async fn insert_enrolled_client(
    tx: &mut LedgerWriteTx,
    id: &str,
    origin: &str,
    digest: &Digest,
) -> Result<(), LedgerError> {
    exec!(tx, |conn| sqlx::query(
        "INSERT INTO azami_enrollment_clients (credential_id, origin, digest) VALUES ($1, $2, $3)"
    )
    .bind(id)
    .bind(origin)
    .bind(digest.as_slice())
    .execute(conn))
}
