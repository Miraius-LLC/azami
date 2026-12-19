use azami_formation::{
    DeliveryHookEvidence, DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
    DeliveryReceiptRecord, DeliveryReceiptSource, DeliveryReceiptStage, FormationDefinition,
    RunStart,
};
use serde_json::json;

use super::*;

#[tokio::test]
async fn sqlite_baseline_event_encodings_preserve_populated_fields() {
    let storage = Storage::open_ledger("sqlite://:memory:", crate::MigrationMode::Explicit)
        .await
        .unwrap();
    check_baseline_event_encodings(storage).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_event_encodings_preserve_populated_fields() {
    let base = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = crate::postgres::connect(&base).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_baseline_codec")
        .execute(&control)
        .await
        .unwrap();
    let mut url = url::Url::parse(&base).unwrap();
    url.query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_baseline_codec");
    let storage = Storage::open_ledger(url.as_str(), crate::MigrationMode::Explicit)
        .await
        .unwrap();
    check_baseline_event_encodings(storage).await;
    sqlx::query("DROP SCHEMA azami_baseline_codec CASCADE")
        .execute(&control)
        .await
        .unwrap();
}

async fn check_baseline_event_encodings(storage: Storage) {
    let run = RunId("run:codec".into());
    let delivery = DeliveryId("delivery:codec".into());
    let operator = SeatingActor::Operator {
        operator_id: "codec-operator".into(),
    };
    let evidence = DeliveryHookEvidence {
        session_id: "codec-session".into(),
        token_digest: [24; 32],
    };
    let cases = [
        (
            "run_started_with_communication",
            "run_started_with_communication",
            1,
            RunTransition::StartWithSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'codec'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'",
                    )
                    .unwrap(),
                    definition_digest: "codec-digest".into(),
                    azami_version: env!("CARGO_PKG_VERSION").into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "codec-operator".into(),
                communication_tag: Some("codec-channel".into()),
                source_run: Some(RunId("run:source".into())),
                seats: 1,
                name: None,
            },
            Some(&operator),
            json!({
                "communication_tag": "codec-channel",
                "source_run_id": "run:source",
                "operator_id": "codec-operator",
                "initial_seats": 1,
            }),
        ),
        (
            "delivery_session_bound",
            "delivery_session_bound",
            2,
            RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: evidence.clone(),
                native_session_id: Some("codec-native-session".into()),
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "evidence": {"session_id": "codec-session", "token_digest": vec![24; 32]},
                "native_session_id": "codec-native-session",
            }),
        ),
        (
            "delivery_fenced_offer_reserved",
            "delivery_fenced_offer_reserved",
            2,
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: delivery.clone(),
                generation: "new-generation".into(),
                previous_generation: Some("previous-generation".into()),
            },
            None,
            json!({
                "delivery": "delivery:codec",
                "generation": "new-generation",
                "previous_generation": "previous-generation",
            }),
        ),
        (
            "delivery_input_not_sent",
            "delivery_input_not_sent",
            1,
            RunTransition::ConfirmDeliveryNoInput {
                delivery: delivery.clone(),
                generation: "new-generation".into(),
                admission_event_id: Some("admission:codec".into()),
                details: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionQueue,
                    reason: DeliveryNonSubmissionReason::DeadlineExpired,
                },
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "generation": "new-generation",
                "admission_event_id": "admission:codec",
                "details": {"route": "session_queue", "reason": "deadline_expired"},
            }),
        ),
        (
            "delivery_receipt_after_end",
            "delivery_receipt_recorded",
            1,
            RunTransition::RecordDeliveryReceipt {
                delivery: delivery.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id: "delivery_receipt_after_end".into(),
                    occurred_at: 10,
                    source_at: Some(9),
                    stage: DeliveryReceiptStage::TurnStarted,
                    source: DeliveryReceiptSource::AgentHook,
                    after_run_end: true,
                },
                hook_evidence: Some(evidence),
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "hook_evidence": {"session_id": "codec-session", "token_digest": vec![24; 32]},
                "after_run_end": true,
            }),
        ),
        (
            "delivery_deferred",
            "delivery_deferred",
            2,
            RunTransition::DeferDelivery {
                delivery,
                generation: Some("new-generation".into()),
                reason: DeliveryDeferralReason::PayloadTooLarge,
            },
            None,
            json!({
                "delivery": "delivery:codec",
                "generation": "new-generation",
                "reason": "payload_too_large",
            }),
        ),
    ];

    // These cases exercise the codec in isolation. Lifecycle and command
    // admission are verified separately with complete histories.
    for (kind, variant, version, transition, actor, facts) in cases {
        let entry = NewLedgerEvent {
            event_id: kind.into(),
            occurred_at: 10,
            source_at: Some(9),
            node_id: Some("codec-node".into()),
            command_id: Some(format!("codec:{kind}")),
            causation_id: Some("codec:cause".into()),
            actor: LedgerActor::default(),
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let result = append(tx.connection(), &entry, actor, None, None).await;
        let sequence = tx.finish(result).await.unwrap();
        let row: EventRow = match &storage.pool {
            Pool::Sqlite(pool) => {
                sqlx::query_as(READ_RANGE)
                    .bind(&run.0)
                    .bind(sequence)
                    .bind(sequence)
                    .fetch_one(pool)
                    .await
            }
            Pool::Postgres(pool) => {
                sqlx::query_as(READ_RANGE)
                    .bind(&run.0)
                    .bind(sequence)
                    .bind(sequence)
                    .fetch_one(pool)
                    .await
            }
        }
        .unwrap();
        assert_eq!(row.event_type, kind);
        assert_eq!(row.schema_version, version, "{kind}");
        let payload: serde_json::Value = serde_json::from_str(&row.transition).unwrap();
        for (key, value) in facts.as_object().unwrap() {
            assert_eq!(payload[variant][key], *value, "{kind}: {key}");
        }
        let decoded = row.decode().unwrap();
        assert_eq!(decoded.sequence, sequence);
        assert_eq!(decoded.entry, entry);
        assert_eq!(decoded.seating_actor.as_ref(), actor);
    }
}
