//! Opt-in qualification of the coordinator announcement budgets.

use super::*;
use azami_formation::{MemberId, RunEvent, RunId, RunTransition, Task, TaskId};
use azami_storage::{LedgerActor, NewLedgerEvent, Storage};
use std::{
    collections::HashMap,
    fs,
    io::{Read as _, Seek as _, SeekFrom},
};

const TEXT: &str = "Fixture maintenance announcement";

pub(super) async fn measure(database: &str, log: &Path) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(
        binary,
        Some(&format!("{database}?application_name=announcement_fixture")),
        None,
    )
    .await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    let pane = operator
        .read_picker_view(Default::default())
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|entry| entry.pane.pane_id == REVIEW_PANE)
        .unwrap();
    let storage = Arc::new(
        Storage::connect(&format!("{database}?application_name=ordinary_writer"))
            .await
            .unwrap(),
    );
    start_team(&operator, &pane, "budget-01").await;
    samples(&fixture, log, "typical", 2, &[false, true]).await;
    for index in 2..32 {
        start_team(&operator, &pane, &format!("budget-{index:02}")).await;
    }
    for index in 0..128 {
        let id = format!("closed-{index:03}");
        start_team(&operator, &pane, &id).await;
        let close_id = format!("end-{id}");
        let team = format!("run:{id}");
        let (closed, result) = fixture
            .invoke(
                binary,
                &[
                    "team",
                    "close",
                    "--operator",
                    "--team",
                    &team,
                    "--command-id",
                    &close_id,
                ],
            )
            .await;
        assert!(closed, "{result}");
    }
    for index in 0..32 {
        let (team, member) = if index == 0 {
            (TEAM.to_owned(), "leader")
        } else {
            (format!("run:budget-{index:02}"), "peer")
        };
        for entry in 0..256 {
            append_task(&storage, &team, member, entry).await;
        }
    }
    let writer = storage.clone();
    let ordinary = tokio::spawn(async move {
        for index in 256..10_000 {
            append_task(&writer, TEAM, "leader", index).await;
            sleep(Duration::from_millis(10)).await;
        }
    });
    samples(&fixture, log, "maximum", 32, &[true]).await;
    start_team(&operator, &pane, "budget-32").await;
    for entry in 0..256 {
        append_task(&storage, "run:budget-32", "peer", entry).await;
    }
    samples(&fixture, log, "maximum", 33, &[false]).await;
    ordinary.abort();
    let _ = ordinary.await;
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn start_team(operator: &Client, pane: &azami_client::PickerPaneObservation, id: &str) {
    let initial_seats = {
        vec![SeatAdd {
            role_id: "lead".into(),
            member_id: "peer".into(),
            target: SeatTarget {
                node_id: pane.node_id.clone(),
                pane_id: REVIEW_PANE.into(),
                session_id: pane.pane.session.session_id.clone(),
                binding_revision: pane.binding_revision.clone().unwrap(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }]
    };
    operator
        .start_run(StartRunRequest {
            team_name: id.into(),
            command_id: id.into(),
            formation_toml:
                "version = 1\nid = 'budget'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n".into(),
            initial_seats,
            ..Default::default()
        })
        .await
        .unwrap_or_else(|error| panic!("failed to start {id}: {error}"));
}

async fn append_task(storage: &Storage, team: &str, member: &str, index: usize) {
    let id = format!("{team}-task-{index}");
    let member = MemberId(member.into());
    azami_storage::test_fixtures::seed_unkeyed_event(
        storage,
        &NewLedgerEvent {
            event_id: id.clone(),
            occurred_at: 2,
            source_at: None,
            actor: LedgerActor {
                member: Some(member.clone()),
                ..Default::default()
            },
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: RunId(team.into()),
                transition: RunTransition::IssueTask {
                    by: member.clone(),
                    task: Task {
                        id: TaskId(id),
                        member,
                        summary: "Fixture task retained in the history".into(),
                        touching: Vec::new(),
                        acceptance: vec!["Retain the task while the Team is active".into()],
                    },
                },
            },
        },
    )
    .await
    .unwrap();
}

async fn samples(
    fixture: &Fixture,
    log: &Path,
    cohort: &str,
    recipients: usize,
    authorities: &[bool],
) {
    let trace = fixture.trace.as_ref().unwrap();
    for index in 0..4 {
        for &operator in authorities {
            let expected = recipients - usize::from(!operator);
            let authority = if operator { "operator" } else { "coordinator" };
            let scope = if operator {
                vec!["--operator"]
            } else {
                vec!["--team", TEAM]
            };
            let mut args = vec!["message", "write", "--all"];
            args.extend_from_slice(&scope);
            let sample = capture(fixture, trace, log, &args, Some(TEXT), operator).await;
            assert_eq!(sample.0["result"]["recorded"], expected);
            let id = sample.0["result"]["command_id"].as_str().unwrap();
            let mut lookup = vec!["message", "write", "--command-id", id];
            lookup.extend_from_slice(&scope);
            let receipt = capture(fixture, trace, log, &lookup, None, operator).await;
            let endpoints = |result: &serde_json::Value| -> Vec<_> {
                result["result"]["recipients"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| (row["team_id"].clone(), row["member_id"].clone()))
                    .collect()
            };
            assert_eq!(endpoints(&receipt.0), endpoints(&sample.0));
            for (action, (_, statements, writer_ms, wire_bytes, ordinary)) in
                [("send", sample), ("lookup", receipt)]
            {
                println!(
                    "ANNOUNCEMENT_BUDGET,{cohort},{authority},{index},{expected},{action},{statements},{writer_ms},{wire_bytes},{ordinary}"
                );
            }
        }
    }
}

async fn capture(
    fixture: &Fixture,
    trace: &RpcTrace,
    log: &Path,
    args: &[&str],
    body: Option<&str>,
    operator: bool,
) -> (serde_json::Value, usize, u64, usize, usize) {
    trace.take();
    trace.take_requests();
    trace.response_sizes.lock().unwrap().clear();
    trace
        .measure_responses
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let mut reader = fs::File::open(log).unwrap();
    reader.seek(SeekFrom::End(0)).unwrap();
    let (status, result) = fixture
        .invoke_from(Path::new(CURRENT), PANE, args, body, operator)
        .await;
    trace
        .measure_responses
        .store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(status.success(), "{result}");
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    assert_eq!(trace.take_requests(), (1, 2));
    let sizes = trace.response_sizes.lock().unwrap().clone();
    assert_eq!(sizes.len(), 2, "{sizes:?}");
    let mut entries = String::new();
    reader.read_to_string(&mut entries).unwrap();
    let (statements, writer_ms, ordinary) = postgres_counts(&entries);
    assert!(statements > 0);
    assert_eq!(writer_ms.is_some(), body.is_some());
    (
        result,
        statements,
        writer_ms.unwrap_or_default(),
        *sizes.iter().max().unwrap(),
        ordinary,
    )
}

fn postgres_counts(entries: &str) -> (usize, Option<u64>, usize) {
    let mut statements = 0;
    let mut acquired = HashMap::<&str, (u64, bool)>::new();
    let mut max_hold = None;
    let mut ordinary = 0;
    for line in entries.lines() {
        let columns: Vec<_> = line.splitn(4, '|').collect();
        let [timestamp, backend, application, message] = columns.as_slice() else {
            continue;
        };
        let Some((_, query)) = message
            .split_once("  execute ")
            .or_else(|| message.split_once("  statement: "))
        else {
            continue;
        };
        if *application == "ordinary_writer" {
            ordinary += usize::from(query.ends_with("COMMIT"));
            continue;
        }
        if *application != "announcement_fixture" {
            continue;
        }
        statements += 1;
        let time = timestamp.replace('.', "").parse::<u64>().unwrap();
        if query.contains("SELECT pg_advisory_xact_lock") {
            assert!(acquired.insert(*backend, (time, false)).is_none());
        }
        if let Some((_, announcement)) = acquired.get_mut(*backend)
            && (query.contains("INSERT INTO azami_message_preparations")
                || query.ends_with("SAVEPOINT message_submission"))
        {
            *announcement = true;
        }
        if (query.ends_with("COMMIT") || query.ends_with("ROLLBACK"))
            && let Some((start, true)) = acquired.remove(*backend)
        {
            max_hold = Some(max_hold.unwrap_or(0).max(time - start));
        }
    }
    assert!(
        acquired.values().all(|(_, announcement)| !announcement),
        "incomplete announcement writer transaction"
    );
    (statements, max_hold, ordinary)
}
