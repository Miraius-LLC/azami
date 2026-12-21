use super::*;
use crate::MemberPlacement;
use std::{cell::Cell, time::Instant};

use azami_formation::DeliveryDeferralReason;

const ORIGIN: &str = "https://directory.example.test";
const DIGEST: [u8; 32] = [72; 32];
// (total Events, Delivery Events, ended), with all source identities removed.
const TEAMS: [(usize, usize, bool); 29] = [
    (30639, 24343, false),
    (19377, 13031, false),
    (6779, 5365, false),
    (3652, 2671, false),
    (2303, 1840, false),
    (1874, 1163, true),
    (1727, 1007, true),
    (1491, 1328, false),
    (1126, 691, true),
    (526, 323, true),
    (513, 419, false),
    (383, 215, true),
    (277, 160, true),
    (141, 132, false),
    (118, 86, false),
    (21, 10, true),
    (15, 5, true),
    (12, 5, true),
    (12, 5, true),
    (12, 5, true),
    (12, 5, true),
    (12, 5, true),
    (12, 5, true),
    (11, 5, true),
    (11, 5, true),
    (11, 5, true),
    (11, 5, true),
    (10, 3, true),
    (3, 0, true),
];

tokio::task_local! {
    static ROWS: Cell<usize>;
}

pub(in crate::ledger) fn count_rows(rows: usize) {
    let _ = ROWS.try_with(|total| total.set(total.get() + rows));
}

#[tokio::test]
#[ignore = "performance trial uses a synthetic 71,091-Event Ledger"]
async fn sqlite_directory_trial() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("directory.sqlite").display()
    );
    trial(Storage::connect(&url).await.unwrap(), "sqlite").await;
}

#[tokio::test]
#[ignore = "performance trial requires an empty disposable PostgreSQL database"]
async fn postgres_directory_trial() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    trial(Storage::connect(&url).await.unwrap(), "postgres").await;
}

async fn fixture(storage: &Storage, binding: &SeatBinding) {
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    crate::test_fixtures::seed_enrolled_worker(storage, &binding.node_id, ORIGIN, &DIGEST)
        .await
        .unwrap();
    for (index, (total, evidence, ended)) in TEAMS.into_iter().enumerate() {
        let id = format!("directory-{index:02}");
        let owner = if index % 3 == 2 {
            "other-owner"
        } else {
            "operator"
        };
        let mut seat = binding.clone();
        if !matches!(index, 0 | 5 | 13) {
            seat.pane_id = format!("pane-{index}");
            seat.session_id = format!("session-{index}");
        }
        seed_owned(storage, &id, owner, &seat, false).await;
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let member = MemberId("member".into());
        let run = RunId(id.clone());
        let operator = SeatingActor::Operator {
            operator_id: owner.into(),
        };
        for offset in 0..total - 2 {
            let number = offset / 3;
            let delivery = DeliveryId(format!("{id}-notice-{number}"));
            let transition = if offset < evidence {
                match offset % 3 {
                    0 => RunTransition::RegisterMessageNotice {
                        delivery,
                        member: member.clone(),
                        destination: seat.clone(),
                    },
                    1 => RunTransition::ReserveFencedDeliveryOffer {
                        delivery,
                        generation: "fixture".into(),
                        previous_generation: None,
                    },
                    _ => RunTransition::DeferDelivery {
                        delivery,
                        generation: Some("fixture".into()),
                        reason: DeliveryDeferralReason::WorkerMaintenance,
                    },
                }
            } else if ended && offset == total - 3 {
                RunTransition::End
            } else {
                RunTransition::RecordMessage { by: member.clone() }
            };
            let event_id = match &transition {
                RunTransition::RegisterMessageNotice { delivery, .. } => delivery.0.clone(),
                _ => format!("{id}-row-{offset}"),
            };
            let lifecycle_actor = matches!(transition, RunTransition::End).then_some(&operator);
            let entry = NewLedgerEvent {
                event_id,
                command_id: None,
                occurred_at: 2,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: (offset < evidence).then(|| seat.node_id.clone()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition,
                },
            };
            append(tx.connection(), &entry, lifecycle_actor, None, None)
                .await
                .unwrap_or_else(|error| panic!("fixture {id}, Event {offset}: {error}"));
        }
        tx.finish(Ok(())).await.unwrap();
    }
}

#[derive(Clone, Copy)]
enum Arm {
    Baseline,
    Active,
    Shared,
}

impl Arm {
    fn label(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Active => "active",
            Self::Shared => "shared",
        }
    }
}

// The two earlier Execute paths in 9c5aa6d6 and 9836b9bb, with row
// counting added around the baseline's per-Team range reads.
async fn earlier_execute(
    storage: &Storage,
    query: MemberEntryQuery<'_>,
    expected: &[MemberPlacement],
    active: bool,
) -> Result<Vec<Run>, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let result = async {
        let placements = member_entry::read_member_placements_inspecting(
            &mut tx.0,
            query,
            (ORIGIN, &DIGEST),
            active,
            |_, _, _, _| {},
        )
        .await?;
        assert_eq!(placements, expected);
        if active {
            return Storage::read_directory_teams(&mut tx.0).await;
        }
        const IDS: &str = "SELECT DISTINCT run_id FROM azami_ledger_events ORDER BY run_id";
        let ids: Vec<String> = match tx.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query_scalar(IDS).fetch_all(conn).await,
            LedgerConnection::Postgres(conn) => sqlx::query_scalar(IDS).fetch_all(conn).await,
        }
        .map_err(|_| LedgerError::Read)?;
        let mut teams = Vec::with_capacity(ids.len());
        for id in ids {
            let rows = read_run_events_through(tx.connection(), &RunId(id), i64::MAX).await?;
            count_rows(rows.len());
            let events: Vec<_> = rows.into_iter().map(|row| row.entry.event).collect();
            teams.push(Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?);
        }
        teams.sort_by(|left, right| left.id().0.cmp(&right.id().0));
        Ok(teams)
    }
    .await;
    tx.finish(result).await
}

async fn trial(storage: Storage, backend: &str) {
    let binding = SeatBinding {
        node_id: "fixture-node".into(),
        pane_id: "fixture-pane".into(),
        session_id: "fixture-session".into(),
    };
    fixture(&storage, &binding).await;
    let query = MemberEntryQuery {
        binding: &binding,
        team: None,
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let prepare = |access| {
        storage.with_member_entry_authority(
            query,
            (ORIGIN, &DIGEST),
            access,
            true,
            |_, _| true,
            |placements, unseated, authorized| {
                assert!(!unseated);
                assert!(authorized);
                Ok(placements)
            },
        )
    };
    let expected = prepare(MemberEntryAccess::ReadSnapshot).await.unwrap();
    assert_eq!(expected.len(), 2);
    let expected_ids: Vec<_> = TEAMS
        .iter()
        .enumerate()
        .filter(|(index, (_, _, ended))| !ended && index % 3 != 2)
        .map(|(index, _)| format!("directory-{index:02}"))
        .collect();
    let active_rows: usize = TEAMS
        .iter()
        .filter(|(_, _, ended)| !ended)
        .map(|(n, _, _)| n)
        .sum();
    let selected_rows = TEAMS[0].0 + TEAMS[13].0;
    let sample = async |phase, pair, order, arm: Arm| {
        let (prepare_rows, prepare_us) = ROWS
            .scope(Cell::new(0), async {
                let access = match arm {
                    Arm::Baseline => MemberEntryAccess::ReadSnapshot,
                    _ => MemberEntryAccess::ActiveDirectory,
                };
                let start = Instant::now();
                let placements = prepare(access).await.unwrap();
                let elapsed = start.elapsed().as_micros();
                assert_eq!(placements, expected);
                (ROWS.with(Cell::get), elapsed)
            })
            .await;
        let (execute_rows, execute_us) = ROWS
            .scope(Cell::new(0), async {
                let start = Instant::now();
                let teams = match arm {
                    Arm::Shared => {
                        storage
                            .read_member_directory_snapshot(&binding, (ORIGIN, &DIGEST), |actual| {
                                assert_eq!(actual, expected);
                                Ok(())
                            })
                            .await
                    }
                    Arm::Baseline => earlier_execute(&storage, query, &expected, false).await,
                    Arm::Active => earlier_execute(&storage, query, &expected, true).await,
                }
                .unwrap();
                let elapsed = start.elapsed().as_micros();
                let visible: Vec<_> = teams
                    .iter()
                    .filter(|team| !team.is_ended() && team.operator_id() == Some("operator"))
                    .map(|team| &team.id().0)
                    .collect();
                assert_eq!(visible, expected_ids.iter().collect::<Vec<_>>());
                (ROWS.with(Cell::get), elapsed)
            })
            .await;
        let counts = match arm {
            Arm::Baseline => (
                selected_rows + TEAMS[5].0,
                selected_rows + TEAMS[5].0 + 71_091,
            ),
            Arm::Active => (selected_rows, selected_rows + active_rows),
            Arm::Shared => (selected_rows, active_rows),
        };
        assert_eq!((prepare_rows, execute_rows), counts);
        println!(
            "{backend}\t{phase}\t{pair}\t{order}\t{}\t{prepare_rows}\t{execute_rows}\t{prepare_us}\t{execute_us}",
            arm.label()
        );
    };
    for (order, arm) in [Arm::Baseline, Arm::Active, Arm::Shared]
        .into_iter()
        .enumerate()
    {
        sample("warm", 0, order, arm).await;
    }
    for pair in 0..5 {
        for order in 0..2 {
            sample("aa", pair, order, Arm::Baseline).await;
        }
    }
    for (phase, candidate) in [("active", Arm::Active), ("shared", Arm::Shared)] {
        for pair in 0..10 {
            let mut pair_arms = [Arm::Baseline, candidate];
            if pair % 2 != 0 {
                pair_arms.reverse();
            }
            for (order, arm) in pair_arms.into_iter().enumerate() {
                sample(phase, pair, order, arm).await;
            }
        }
    }
}
