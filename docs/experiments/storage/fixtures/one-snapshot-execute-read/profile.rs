impl Storage {
    pub async fn profile_team_history(&self, run: &RunId) -> Result<(), LedgerError> {
        use sqlx::FromRow;
        use std::{collections::BTreeMap, time::Instant};

        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let LedgerConnection::Postgres(conn) = tx.connection() else {
                return Err(LedgerError::Read);
            };
            let explain = format!("EXPLAIN (ANALYZE, SERIALIZE BINARY) {READ_RANGE}");
            macro_rules! fetch_plan { ($conn:expr) => { sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(explain.as_str()))
                .bind(&run.0).bind(i64::MIN).bind(i64::MAX).fetch_all($conn) }; }
            let mut kinds = BTreeMap::<String, (usize, usize)>::new();
            for sample in 0..=12 {
                let early_plan = if sample % 2 == 0 {
                    Some(fetch_plan!(&mut *conn).await.map_err(|_| LedgerError::Read)?)
                } else { None };
                let started = Instant::now();
                let wire = sqlx::query(READ_RANGE).bind(&run.0).bind(i64::MIN).bind(i64::MAX)
                    .fetch_all(&mut *conn).await.map_err(|_| LedgerError::Read)?;
                let fetch = started.elapsed().as_nanos();
                let started = Instant::now();
                let rows = wire.iter().map(EventRow::from_row)
                    .collect::<Result<Vec<_>, _>>().map_err(|_| LedgerError::Read)?;
                let typed = started.elapsed().as_nanos();
                if sample == 0 {
                    for row in &rows {
                        let (count, bytes) = kinds.entry(row.event_type.clone()).or_default();
                        *count += 1;
                        *bytes += idle_event_row_bytes(row);
                    }
                }
                let started = Instant::now();
                let events = decode_history(rows)?;
                let decoded = started.elapsed().as_nanos();
                let started = Instant::now();
                let projected = events.into_iter().map(|row| row.entry.event).collect::<Vec<_>>();
                let count = projected.len();
                let state = Run::replay(&projected).map_err(|_| LedgerError::InvalidEvent)?;
                let replay = started.elapsed().as_nanos();
                std::hint::black_box(state);
                let plan = match early_plan {
                    Some(plan) => plan,
                    None => fetch_plan!(&mut *conn).await.map_err(|_| LedgerError::Read)?,
                };
                eprintln!("HISTORY_PROFILE {sample} {count} {fetch} {typed} {decoded} {replay}");
                for line in plan {
                    if line.starts_with("Execution Time:") || line.starts_with("Serialization:") {
                        eprintln!("HISTORY_SQL {sample} {line}");
                    }
                }
            }
            for (kind, (count, bytes)) in kinds {
                eprintln!("HISTORY_KIND {kind} {count} {bytes}");
            }
            Ok(())
        }.await;
        tx.finish(result).await
    }
}
