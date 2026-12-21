use super::{Payload, RunTransition};
use crate::ledger::{EventRow, LedgerActor, NewLedgerEvent};
use crate::{MigrationMode, Pool, Storage};
use azami_formation::{FormationDefinition, MemberId, RoleId, Run, RunEvent, RunId, RunStart};
use sqlx::{FromRow, Row};
use std::hint::black_box;

const COUNT: usize = 1_000;
const REPEATS: usize = 32;
const QUERY: &str = "SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
    occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
    command_id, causation_id, transition
    FROM azami_ledger_events WHERE run_id = ? AND sequence <= ? ORDER BY sequence";

fn fixture(run: &RunId) -> Vec<NewLedgerEvent> {
    let definition = FormationDefinition::from_toml(
        "version=1\nid='survey'\ncoordinator='lead'\n[[roles]]\nid='lead'\n",
    )
    .unwrap();
    let start = RunTransition::Start(Box::new(RunStart {
        definition,
        definition_digest: "fixture".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    }));
    std::iter::once(start)
        .chain((1..COUNT).map(|i| RunTransition::SeatMember {
            member: MemberId(format!("member-{i}")),
            role: RoleId("lead".into()),
        }))
        .enumerate()
        .map(|(i, transition)| NewLedgerEvent {
            event_id: format!("event-{i}"),
            occurred_at: i64::try_from(i).unwrap(),
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        })
        .collect()
}

#[tokio::test]
#[ignore]
async fn measure_replay_stages() {
    let Ok(mode) = std::env::var("AZAMI_REPLAY_STAGE") else {
        return;
    };
    let path = std::env::var("AZAMI_REPLAY_DB").unwrap();
    let run_id = RunId("survey".into());
    let fixture = fixture(&run_id);
    if mode == "init" {
        let storage = Storage::connect(&format!("sqlite://{path}?mode=rwc"))
            .await
            .unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        for (i, entry) in fixture.iter().enumerate() {
            assert_eq!(
                storage.append_run_event(entry).await.unwrap(),
                i64::try_from(i + 1).unwrap()
            );
        }
        return;
    }

    let storage = Storage::connect(&format!("sqlite://{path}?mode=ro"))
        .await
        .unwrap();
    let Pool::Sqlite(pool) = &storage.pool else {
        unreachable!();
    };
    let fetch = || {
        sqlx::query(QUERY)
            .bind(&run_id.0)
            .bind(i64::MAX)
            .fetch_all(pool)
    };
    let rows = fetch().await.unwrap();
    let json: Vec<&str> = rows.iter().map(|row| row.get("transition")).collect();
    let payloads: Vec<Payload> = json
        .iter()
        .map(|value| serde_json::from_str(value).unwrap())
        .collect();
    let records = storage.read_run_events(&run_id).await.unwrap();
    for (i, (record, entry)) in records.iter().zip(&fixture).enumerate() {
        assert_eq!(record.sequence, i64::try_from(i + 1).unwrap());
        assert_eq!(record.schema_version, 1);
        assert_eq!(&record.entry, entry);
    }
    assert_eq!(records.len(), COUNT);
    let history: Vec<_> = records
        .into_iter()
        .map(|record| record.entry.event)
        .collect();
    let expected = Run::replay(&history).unwrap();
    assert_eq!(
        expected.occupant(&RoleId("lead".into())),
        Some(&MemberId("member-999".into()))
    );

    let payload_sets = if matches!(mode.as_str(), "codec" | "codec-setup") {
        (0..REPEATS)
            .map(|_| {
                json.iter()
                    .map(|value| serde_json::from_str::<Payload>(value).unwrap())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    match mode.as_str() {
        "setup" => {}
        "codec-setup" => drop(black_box(payload_sets)),
        "sql" => {
            for _ in 0..REPEATS {
                black_box(fetch().await.unwrap());
            }
        }
        "row" => {
            for _ in 0..REPEATS {
                let extracted = rows
                    .iter()
                    .map(|row| EventRow::from_row(row).unwrap())
                    .collect::<Vec<_>>();
                black_box(extracted);
            }
        }
        "json" => {
            for _ in 0..REPEATS {
                let decoded = json
                    .iter()
                    .map(|value| serde_json::from_str::<Payload>(value).unwrap())
                    .collect::<Vec<_>>();
                black_box(decoded);
            }
        }
        "codec" => {
            for payloads in payload_sets {
                let transitions = payloads
                    .into_iter()
                    .map(RunTransition::from)
                    .collect::<Vec<_>>();
                black_box(transitions);
            }
        }
        "codec-total" => {
            for _ in 0..REPEATS {
                let transitions = json
                    .iter()
                    .map(|value| super::decode(value).unwrap())
                    .collect::<Vec<_>>();
                black_box(transitions);
            }
        }
        "replay" => {
            for _ in 0..REPEATS {
                assert_eq!(Run::replay(black_box(&history)).unwrap(), expected);
            }
        }
        "read-replay" => {
            for _ in 0..REPEATS {
                let events = storage
                    .read_run_events(&run_id)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|record| record.entry.event)
                    .collect::<Vec<_>>();
                assert_eq!(Run::replay(black_box(&events)).unwrap(), expected);
            }
        }
        _ => panic!("unknown benchmark stage"),
    }
    black_box(payloads);
    println!("verified {COUNT} events and final member");
}
