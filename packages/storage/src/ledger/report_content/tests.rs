use std::{hint::black_box, time::Instant};

use azami_formation::{MemberId, Report, ReportId, ReportKind, TaskId};

use super::super::{EventRow, SCHEMA_VERSION};
use super::*;

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const REPORT: &str = r#"{"record_report":{"assignment":"task:fixture","report":{"id":"report:fixture","kind":"progress","by":"member-1"}}}"#;

fn envelope(facts: &str) -> String {
    format!(r#"{{"facts":{facts},"body_sha256":"{DIGEST}"}}"#)
}

fn row(sequence: i64, schema_version: i64, transition: String) -> EventRow {
    EventRow {
        sequence,
        schema_version,
        transition,
        event_id: format!("event:report-fixture-{sequence:05}"),
        run_id: "run:history-fixture".into(),
        assignment_id: Some("task:fixture".into()),
        event_type: KIND.into(),
        occurred_at: 1_800_000_000_000 + sequence,
        source_at: None,
        actor_member_id: Some("member-1".into()),
        actor_role_id: Some("reviewer".into()),
        actor_session_id: Some("session:fixture".into()),
        node_id: Some("node:fixture".into()),
        command_id: Some(format!("command:report-fixture-{sequence:05}")),
        causation_id: None,
        actor_kind: None,
        actor_operator_id: None,
    }
}

// The report arm before conversion to a newtype. Keep an independent Serde
// shape so a change to the stored codec cannot update both sides of the test.
#[derive(Deserialize)]
enum LegacyFacts {
    #[serde(rename = "record_report")]
    AssignmentReported {
        assignment: String,
        report: LegacyReport,
    },
}

#[derive(Deserialize)]
struct LegacyReport {
    id: String,
    kind: LegacyKind,
    by: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum LegacyKind {
    Progress,
    Result,
}

fn old_report_facts(json: &str) -> Result<RunTransition, LedgerError> {
    let LegacyFacts::AssignmentReported { assignment, report } =
        serde_json::from_str(json).map_err(|_| LedgerError::InvalidEvent)?;
    Ok(RunTransition::RecordReport {
        task: TaskId(assignment),
        report: Report {
            id: ReportId(report.id),
            by: MemberId(report.by),
            kind: match report.kind {
                LegacyKind::Progress => ReportKind::Progress,
                LegacyKind::Result => ReportKind::Result,
            },
        },
    })
}

fn old_envelope(payload: &str) -> Result<(String, String), LedgerError> {
    let payload: Payload = serde_json::from_str(payload).map_err(|_| LedgerError::InvalidEvent)?;
    if payload.body_sha256.len() != 64
        || !payload
            .body_sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(LedgerError::InvalidEvent);
    }
    let facts = serde_json::to_string(&payload.facts).map_err(|_| LedgerError::InvalidEvent)?;
    Ok((facts, payload.body_sha256))
}

fn old_decode(payload: &str) -> Result<(RunTransition, String), LedgerError> {
    let (facts, digest) = old_envelope(payload)?;
    let transition = v1::decode(&facts).map_err(|_| LedgerError::InvalidEvent)?;
    if !matches!(transition, RunTransition::RecordReport { .. }) {
        return Err(LedgerError::InvalidEvent);
    }
    Ok((transition, digest))
}

#[test]
fn v2_report_matches_the_previous_text_decoder() {
    let cases = [
        ("canonical", REPORT, true),
        (
            "sequence variant",
            r#"{"record_report":["task:fixture",["report:fixture","progress","member-1"]]}"#,
            true,
        ),
        (
            "sequence report",
            r#"{"record_report":{"assignment":"task:fixture","report":["report:fixture","progress","member-1"]}}"#,
            true,
        ),
        (
            "tagged unit kind",
            r#"{"record_report":["task:fixture",["report:fixture",{"progress":null},"member-1"]]}"#,
            true,
        ),
        (
            "duplicate tag",
            r#"{"record_report":null,"record_report":["task:fixture",["report:fixture","progress","member-1"]]}"#,
            true,
        ),
        (
            "duplicate nested field",
            r#"{"record_report":{"assignment":"task:fixture","report":{"id":42,"id":"report:fixture","kind":"progress","by":"member-1"}}}"#,
            true,
        ),
        (
            "duplicate assignment",
            r#"{"record_report":{"assignment":"task:old","assignment":"task:fixture","report":["report:fixture","progress","member-1"]}}"#,
            true,
        ),
        (
            "unknown inner fields",
            r#"{"record_report":{"assignment":"task:fixture","unused":{"big":18446744073709551616},"report":{"id":"report:fixture","kind":"progress","by":"member-1","unused":1e300}}}"#,
            true,
        ),
        (
            "unicode escapes",
            r#"{"record_report":["task:\u0066ixture",["report:\u0066ixture","progress","memb\u0065r-1"]]}"#,
            true,
        ),
        (
            "large integer for ID",
            r#"{"record_report":["task:fixture",[18446744073709551616,"progress","member-1"]]}"#,
            false,
        ),
        (
            "out-of-range exponent",
            r#"{"record_report":{"assignment":"task:fixture","report":["report:fixture","progress","member-1"],"ignored":1e1000}}"#,
            false,
        ),
        (
            "extra sequence element",
            r#"{"record_report":["task:fixture",["report:fixture","progress","member-1"],null]}"#,
            false,
        ),
        (
            "missing field",
            r#"{"record_report":{"assignment":"task:fixture","report":{"id":"report:fixture","by":"member-1"}}}"#,
            false,
        ),
        (
            "unknown enum",
            r#"{"record_report":["task:fixture",["report:fixture","other","member-1"]]}"#,
            false,
        ),
        (
            "other transition",
            r#"{"acknowledge_assignment":{"by":"member-1","assignment":"task:fixture"}}"#,
            false,
        ),
        (
            "extra tag",
            r#"{"record_report":["task:fixture",["report:fixture","progress","member-1"]],"extra":{}}"#,
            false,
        ),
        ("broken facts", r#"{"record_report":{"#, false),
        ("null facts", "null", false),
    ];
    for (label, facts, accepted) in cases {
        let raw = envelope(facts);
        let previous = old_envelope(&raw)
            .and_then(|(facts, digest)| old_report_facts(&facts).map(|report| (report, digest)));
        assert_eq!(previous.is_ok(), accepted, "{label}: {previous:?}");
        assert_eq!(decode(&raw), previous, "{label}");
    }

    for raw in [
        envelope(REPORT).replace(DIGEST, &DIGEST.to_uppercase()),
        envelope(REPORT).replace(DIGEST, "short"),
        format!(r#"{{"facts":{REPORT},"body_sha256":"{DIGEST}","extra":true}}"#),
        format!(r#"{{"facts":{REPORT},"facts":{REPORT},"body_sha256":"{DIGEST}"}}"#),
        format!(r#"{{"facts":{REPORT},"body_sha256":"{DIGEST}","body_sha256":"{DIGEST}"}}"#),
        format!(r#"{{"facts":{REPORT}}}"#),
    ] {
        assert_eq!(old_decode(&raw), Err(LedgerError::InvalidEvent));
        assert_eq!(decode(&raw), Err(LedgerError::InvalidEvent));
    }
}

#[test]
fn report_rows_keep_their_version_and_envelope_errors() {
    let supported = row(1, VERSION, envelope(REPORT));
    let expected = old_report_facts(REPORT).unwrap();
    let decoded = supported.clone().decode().unwrap();
    assert_eq!(decoded.entry.event.transition, expected);
    assert_eq!(decoded.report_body_digest.as_deref(), Some(DIGEST));

    assert_eq!(
        row(1, SCHEMA_VERSION, REPORT.into()).decode(),
        Err(LedgerError::UnsupportedSchemaVersion(SCHEMA_VERSION))
    );
    assert_eq!(v1::encode(&expected).unwrap(), REPORT);

    let unknown = row(1, 999, envelope(REPORT));
    assert_eq!(
        unknown.decode(),
        Err(LedgerError::UnsupportedSchemaVersion(999))
    );
    let wrong_kind = EventRow {
        event_type: "assignment_acknowledged".into(),
        ..supported.clone()
    };
    assert_eq!(
        wrong_kind.decode(),
        Err(LedgerError::UnsupportedSchemaVersion(VERSION))
    );
    let wrong_task = EventRow {
        assignment_id: Some("task:other".into()),
        ..supported.clone()
    };
    assert_eq!(wrong_task.decode(), Err(LedgerError::InvalidEvent));
    let wrong_actor = EventRow {
        actor_member_id: Some("member-2".into()),
        ..supported
    };
    assert_eq!(wrong_actor.decode(), Err(LedgerError::InvalidEvent));
}

#[test]
#[ignore = "records release-profile experiment samples"]
fn measure_report_decoders() {
    let rows: Vec<_> = (0..11_800)
        .map(|sequence| {
            let kind = if sequence % 2 == 0 { "progress" } else { "result" };
            let facts = format!(
                r#"{{"record_report":{{"assignment":"task:fixture","report":{{"id":"report:fixture-{sequence:05}","kind":"{kind}","by":"member-1"}}}}}}"#
            );
            if sequence < 200 {
                row(sequence, SCHEMA_VERSION, facts)
            } else {
                row(sequence, VERSION, envelope(&facts))
            }
        })
        .collect();

    for row in &rows {
        if row.schema_version == VERSION {
            let decoded = row.clone().decode().unwrap();
            let (facts, digest) = old_envelope(&row.transition).unwrap();
            assert_eq!(decoded.report_body_digest.as_deref(), Some(digest.as_str()));
            assert_eq!(
                decoded.entry.event.transition,
                old_report_facts(&facts).unwrap()
            );
        } else {
            assert_eq!(
                v1::decode(&row.transition).unwrap(),
                old_report_facts(&row.transition).unwrap()
            );
        }
    }

    emit_column_bytes(&rows);
    let measure = |candidate: bool| {
        let start = Instant::now();
        for row in black_box(&rows) {
            if row.schema_version == SCHEMA_VERSION {
                black_box(v1::decode(&row.transition).unwrap());
            } else {
                black_box(
                    if candidate {
                        decode(&row.transition)
                    } else {
                        old_decode(&row.transition)
                    }
                    .unwrap(),
                );
            }
        }
        start.elapsed().as_nanos()
    };
    for _ in 0..2 {
        measure(false);
        measure(true);
    }
    for phase in ["aa", "ab"] {
        for pair in 0..8 {
            let mut arms = [
                ("old", false),
                (
                    if phase == "aa" { "old-control" } else { "new" },
                    phase == "ab",
                ),
            ];
            if pair % 2 == 1 {
                arms.reverse();
            }
            for (order, (arm, candidate)) in arms.into_iter().enumerate() {
                println!(
                    "pair,{phase},{},{},{arm},{}",
                    pair + 1,
                    order + 1,
                    measure(candidate)
                );
            }
        }
    }

    let reports: Vec<_> = rows
        .iter()
        .filter(|row| row.schema_version == VERSION)
        .collect();
    let parsed: Vec<_> = reports
        .iter()
        .map(|row| serde_json::from_str::<Payload>(&row.transition).unwrap())
        .collect();
    for batch in 0..8 {
        for offset in 0..3 {
            match (batch + offset) % 3 {
                0 => {
                    let start = Instant::now();
                    for row in black_box(&reports) {
                        black_box(serde_json::from_str::<Payload>(&row.transition).unwrap());
                    }
                    println!(
                        "stage,envelope,{},{}",
                        batch + 1,
                        start.elapsed().as_nanos()
                    );
                }
                1 => {
                    let values: Vec<_> =
                        parsed.iter().map(|payload| payload.facts.clone()).collect();
                    let start = Instant::now();
                    for facts in black_box(values) {
                        black_box(v1::decode_report_facts(facts).unwrap());
                    }
                    println!("stage,facts,{},{}", batch + 1, start.elapsed().as_nanos());
                }
                _ => {
                    let start = Instant::now();
                    for payload in black_box(&parsed) {
                        assert!(black_box(valid_digest(&payload.body_sha256)));
                    }
                    println!("stage,digest,{},{}", batch + 1, start.elapsed().as_nanos());
                }
            }
        }
    }
}

fn emit_column_bytes(rows: &[EventRow]) {
    let mut columns = [0; 17];
    let text_len = |s: &Option<String>| s.as_ref().map_or(0, String::len);
    for r in rows {
        let widths = [
            8,
            r.event_id.len(),
            r.run_id.len(),
            text_len(&r.assignment_id),
            r.event_type.len(),
            8,
            8,
            r.source_at.map_or(0, |_| 8),
            text_len(&r.actor_member_id),
            text_len(&r.actor_role_id),
            text_len(&r.actor_session_id),
            text_len(&r.node_id),
            text_len(&r.command_id),
            text_len(&r.causation_id),
            r.transition.len(),
            text_len(&r.actor_kind),
            text_len(&r.actor_operator_id),
        ];
        for (total, width) in columns.iter_mut().zip(widths) {
            *total += width;
        }
    }
    let names = [
        "sequence",
        "event_id",
        "run_id",
        "assignment_id",
        "event_type",
        "schema_version",
        "occurred_at",
        "source_at",
        "actor_member_id",
        "actor_role_id",
        "actor_session_id",
        "node_id",
        "command_id",
        "causation_id",
        "transition",
        "actor_kind",
        "actor_operator_id",
    ];
    for (name, bytes) in names.into_iter().zip(columns) {
        println!("column,{name},{bytes},{},{}", rows.len() * 4, rows.len());
    }
    println!("framing,row_header,{},{}", rows.len() * 7, rows.len());
}
