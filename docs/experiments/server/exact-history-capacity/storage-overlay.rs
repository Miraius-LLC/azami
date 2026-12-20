// Included temporarily at the end of packages/storage/src/ledger.rs.
impl Storage {
    pub async fn memory_probe_fill(
        &self,
        team: &RunId,
        member: &MemberId,
        rows: i32,
    ) -> Result<(), LedgerError> {
        let encoded = v1::encode(&RunTransition::RecordMessage { by: member.clone() })
            .map_err(|_| LedgerError::InvalidEvent)?;
        let mut writer = ledger_write!(self).await?;
        let LedgerConnection::Postgres(connection) = writer.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let outcome = sqlx::query(
            "INSERT INTO azami_ledger_events
                 (event_id, run_id, event_type, schema_version, occurred_at, transition)
             SELECT $1 || '-sample-' || n, $1, 'message_recorded', 1, 1700000000000, $2
             FROM generate_series(1, $3::integer) n",
        )
        .bind(&team.0)
        .bind(encoded)
        .bind(rows)
        .execute(connection)
        .await
        .map(|_| ())
        .map_err(|_| LedgerError::Write);
        writer.finish(outcome).await
    }

    pub fn memory_probe_stats(&self) -> (usize, usize, usize) {
        self.writer_histories.memory_probe_slots()
    }
}
