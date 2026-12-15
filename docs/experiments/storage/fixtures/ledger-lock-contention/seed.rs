impl Storage {
    pub async fn seed_writer_probe_history(
        &self,
        run: &RunId,
        assignments: &[(TaskId, MemberId)],
    ) -> Result<(usize, String), LedgerError> {
        use sha2::{Digest, Sha256};
        let existing = self.read_run_events(run).await?.len();
        assert!(existing < 10_000 && !assignments.is_empty());
        let mut tx = self.begin_ledger_write().await?;
        let mut digest = Sha256::new();
        for index in existing..10_000 {
            let (task, member) = &assignments[index % assignments.len()];
            let event_id = format!("lock-fixture-event-{index}");
            let transition = RunTransition::RecordReport {
                task: task.clone(),
                report: azami_formation::Report {
                    id: azami_formation::ReportId(format!("report:fixture-{index}")),
                    by: member.clone(),
                    kind: azami_formation::ReportKind::Progress,
                },
            };
            digest.update(v1::encode(&transition).map_err(|_| LedgerError::Write)?.as_bytes());
            digest.update(b"\n");
            append(
                tx.connection(),
                &NewLedgerEvent {
                    event_id: event_id.clone(),
                    occurred_at: 1_700_000_000_000 + i64::try_from(index).unwrap(),
                    source_at: None,
                    actor: LedgerActor { member: Some(member.clone()), ..Default::default() },
                    node_id: None,
                    command_id: Some(event_id),
                    causation_id: None,
                    event: RunEvent { run: run.clone(), transition },
                },
                None,
                None,
                None,
            ).await?;
        }
        tx.finish(Ok(())).await?;
        Ok((self.read_run_events(run).await?.len(), hex::encode(digest.finalize())))
    }
}
