//! v0.0.2 wire fixtures were emitted by the release tag, not this encoder.
use azami_protocol::azami::v1::*;
use buffa::Message;

#[test]
fn release_002_assignment_messages_preserve_names_and_bytes() {
    let bytes = include_bytes!("fixtures/v0.0.2/create.bin");
    let create = CreateAssignmentRequest::decode_from_slice(bytes).unwrap();
    assert_eq!(create.command_id, "command:fixture");
    assert_eq!(create.run_id, "run:fixture");
    assert_eq!(create.member_id, "member:fixture");
    assert_eq!(create.summary, "Inspect the example");
    assert_eq!(create.editable_paths, ["src/"]);
    assert_eq!(create.acceptance_criteria, ["Report findings"]);
    assert_eq!(create.encode_to_vec(), bytes);
    let bytes = include_bytes!("fixtures/v0.0.2/created.bin");
    let created = CreateAssignmentResponse::decode_from_slice(bytes).unwrap();
    assert_eq!(created.assignment_id, "assignment:command:fixture");
    assert_eq!(created.encode_to_vec(), bytes);
    let bytes = include_bytes!("fixtures/v0.0.2/report.bin");
    let report = SubmitReportRequest::decode_from_slice(bytes).unwrap();
    assert_eq!(report.assignment_id, created.assignment_id);
    assert_eq!(report.command_id, "report:fixture");
    assert_eq!(report.kind, ReportKind::Result);
    assert_eq!(report.body, "Example result");
    assert_eq!(report.encode_to_vec(), bytes);
    assert_eq!(
        FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC.procedure,
        "/azami.v1.FormationService/CreateAssignment"
    );
    assert_eq!(
        FORMATION_SERVICE_SUBMIT_REPORT_SPEC.procedure,
        "/azami.v1.FormationService/SubmitReport"
    );
    assert_eq!(
        FORMATION_SERVICE_LIST_ASSIGNMENT_REPORTS_SPEC.procedure,
        "/azami.v1.FormationService/ListAssignmentReports"
    );
}

#[test]
fn release_002_schema_contract_is_preserved() {
    // Compare declarations in their enclosing scope. Additive messages, fields,
    // and methods are allowed; existing names/numbers/routes remain frozen.
    fn declarations(source: &str) -> std::collections::BTreeSet<String> {
        let mut scopes = Vec::new();
        let mut result = std::collections::BTreeSet::new();
        for line in source.lines() {
            let line: String = line
                .split("//")
                .next()
                .unwrap()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            if line.is_empty() {
                continue;
            }
            if line == "}" {
                scopes.pop();
                continue;
            }
            result.insert(format!("{}:{line}", scopes.join("/")));
            if line.ends_with('{') {
                scopes.push(line);
            }
        }
        result
    }
    let original = declarations(include_str!("fixtures/v0.0.2/formation.proto"));
    let current = declarations(include_str!("../proto/azami/v1/formation.proto"));
    let missing: Vec<_> = original.difference(&current).collect();
    assert!(
        missing.is_empty(),
        "changed v0.0.2 declarations: {missing:?}"
    );
}

#[test]
fn old_schema_decodes_status_with_an_unknown_member_overview() {
    use azami_protocol::azami::v1::{ReadRunStatusResponse, RunMemberOverview};
    use buffa::Message;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let response = ReadRunStatusResponse {
        run_id: "run:legacy".into(),
        open_assignments: 3,
        member_overview: Some(RunMemberOverview {
            scope: "run".into(),
            ..Default::default()
        })
        .into(),
        ..Default::default()
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut decoder = Command::new(protoc_bin_vendored::protoc_bin_path().unwrap())
        .arg("--decode=azami.v1.ReadRunStatusResponse")
        .arg(format!(
            "--proto_path={}",
            root.join("tests/fixtures/v0.0.2").display()
        ))
        .arg(format!(
            "--proto_path={}",
            protoc_bin_vendored::include_path().unwrap().display()
        ))
        .arg("formation.proto")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    decoder
        .stdin
        .take()
        .unwrap()
        .write_all(&response.encode_to_vec())
        .unwrap();
    let output = decoder.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("run_id: \"run:legacy\""));
    assert!(text.contains("open_assignments: 3"));
    assert!(!text.contains("member_overview"));
}
