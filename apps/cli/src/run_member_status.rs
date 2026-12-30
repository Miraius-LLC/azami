//! Presentation of ledger facts and independent pane observations.
use std::io::Write;

use azami_client::{RunMemberOverview, StatusReport};
use serde_json::{Value, json};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::formation::escape_terminal_text;
use crate::{
    Failure, Language, catalog::cached_product_catalog, quote_powershell_word, quote_shell_word,
};

pub(super) struct Context<'a> {
    pub run: &'a str,
    pub member: Option<&'a str>,
    pub origin: &'a str,
}

/// Format a Unix timestamp in milliseconds as UTC RFC 3339.
pub fn format_unix_millis(ms: i64) -> Option<String> {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .ok()?
        .format(&time::format_description::well_known::Rfc3339)
        .ok()
}

fn with_server_origin(origin: &str, command: &str, powershell: bool) -> String {
    if powershell {
        format!(
            "& {{ $previousAzamiOrigin = $env:AZAMI_SERVER_URL; $env:AZAMI_SERVER_URL = {}; try {{ {command} }} finally {{ $env:AZAMI_SERVER_URL = $previousAzamiOrigin }} }}",
            quote_powershell_word(origin)
        )
    } else {
        format!("AZAMI_SERVER_URL={} {command}", quote_shell_word(origin))
    }
}

fn report(value: &StatusReport) -> Value {
    json!({
        "task_id": value.task_id, "task_state": value.task_state,
        "report_id": value.report_id, "member_id": value.member_id,
        "kind": match value.kind.as_known() {
            Some(azami_client::ReportKind::Progress) => "progress",
            Some(azami_client::ReportKind::Result) => "result",
            _ => "unknown",
        },
        "sequence": value.sequence, "occurred_at": format_unix_millis(value.occurred_at_unix_ms)
    })
}

pub(super) fn overview(value: Option<&RunMemberOverview>, context: &Context<'_>) -> Value {
    overview_for_shell(value, context, cfg!(windows))
}

fn overview_for_shell(
    value: Option<&RunMemberOverview>,
    context: &Context<'_>,
    powershell: bool,
) -> Value {
    let Some(value) = value else {
        return json!({"availability":"unavailable","reason":"unsupported","scope":"none","members":[]});
    };
    let members: Vec<_> = value.members.iter().map(|row| {
        let observation = row.observation.as_option();
        let mut ids: Vec<&str> = row.open_tasks.iter().map(|task| task.task_id.as_str()).collect();
        if let Some(report) = row.latest_report.as_option() { ids.push(&report.task_id); }
        if let Some(cancel) = row.latest_cancellation.as_option() { ids.push(&cancel.task_id); }
        ids.sort_unstable(); ids.dedup();
        let quote = if powershell { quote_powershell_word } else { quote_shell_word };
        let mut commands: Vec<String> = context.member.map_or_else(Vec::new, |_| {
            ids.iter().map(|task| {
                with_server_origin(context.origin, &format!("azami task read {} --team={}", quote(task), quote(context.run)), powershell)
            }).collect()
        });
        let inspect = if context.member.is_some() { "azami member show" } else { "azami pane list" };
        commands.push(with_server_origin(context.origin, inspect, powershell));
        json!({
            "member_id":row.member_id,"role_id":row.role_id,
            "seat":row.seat.as_option().map(|seat| {
                let mut value = json!({"node_id":seat.node_id,"pane_id":seat.pane_id});
                if let Some(name) = seat.node_display_name.as_ref() {
                    value["node_display_name"] = json!(name);
                }
                value
            }),
            "open_tasks":row.open_tasks.iter().map(|task| json!({"task_id":task.task_id,"has_result":task.has_result,"latest_report":task.latest_report.as_option().map(report)})).collect::<Vec<_>>(),
            "latest_report":row.latest_report.as_option().map(report),
            "latest_cancellation":row.latest_cancellation.as_option().map(|cancel| json!({"task_id":cancel.task_id,"sequence":cancel.sequence,"occurred_at":format_unix_millis(cancel.occurred_at_unix_ms)})),
            "observation":{
                "availability":if observation.is_some_and(|o| o.available) { "available" } else { "unavailable" },
                "continuity":observation.map_or("unknown",|o|o.continuity.as_str()),
                "activity":observation.and_then(|o|o.activity.as_deref()),
                "received_at":observation.and_then(|o|o.received_at_unix_ms).and_then(format_unix_millis),
                "age_ms":observation.and_then(|o|o.age_ms),
                "reason":observation.and_then(|o|o.reason.as_deref()),
                "label":observation.and_then(|o|o.label.as_deref()),
                "delivery_reason":observation.and_then(|o|o.delivery_reason.as_deref())
            },
            "next_commands":commands
        })
    }).collect();
    json!({"availability":if value.scope=="none" {"unavailable"}else{"available"},"reason":if value.scope=="none"{Some("scope_restricted")}else{None},"scope":value.scope,"members":members})
}

fn message(language: Language, name: &str) -> String {
    let key = format!("cli-run-members-{name}");
    cached_product_catalog(language)
        .and_then(|catalog| catalog.render(&key, &[]).ok())
        .or_else(|| {
            cached_product_catalog(Language::English)
                .and_then(|catalog| catalog.render(&key, &[]).ok())
        })
        .unwrap_or(key)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("—")
}

fn line(output: &mut impl Write, value: &str, width: usize) -> Result<(), Failure> {
    let safe = escape_terminal_text(value, false);
    let mut used = 0;
    for word in safe.split_inclusive(' ') {
        if used > 0 && used + word.trim_end().width() > width {
            writeln!(output).map_err(Failure::OutputFailed)?;
            used = 0;
        }
        for character in word.chars() {
            let cells = character.width().unwrap_or(0);
            if used + cells > width && used > 0 {
                writeln!(output).map_err(Failure::OutputFailed)?;
                used = 0;
            }
            write!(output, "{character}").map_err(Failure::OutputFailed)?;
            used += cells;
        }
    }
    writeln!(output).map_err(Failure::OutputFailed)
}

pub(super) fn write(
    value: &Value,
    detailed: Option<&Context<'_>>,
    mut output: impl Write,
    language: Language,
    width: usize,
) -> Result<(), Failure> {
    let width = width.max(2);
    let scope = text(&value["scope"]);
    line(
        &mut output,
        &message(
            language,
            if scope == "self" {
                "self"
            } else if scope == "none" {
                "unavailable"
            } else {
                "all"
            },
        ),
        width,
    )?;
    if scope == "none" {
        return Ok(());
    }
    for row in value["members"].as_array().into_iter().flatten() {
        line(&mut output, "", width)?;
        line(
            &mut output,
            &crate::formation::member_display_id(text(&row["member_id"])),
            width,
        )?;
        let seat = &row["seat"];
        let window = if detailed.is_some() {
            let node = text(&seat["node_id"]);
            let pane = text(&seat["pane_id"]);
            seat["node_display_name"].as_str().map_or_else(
                || format!("{node} / {pane}"),
                |name| format!("{name} ({node}) / {pane}"),
            )
        } else if seat.is_null() {
            "—".to_owned()
        } else {
            let node = seat["node_display_name"]
                .as_str()
                .map_or_else(|| message(language, "unnamed-node"), str::to_owned);
            format!("{node} / {}", text(&seat["pane_id"]))
        };
        line(
            &mut output,
            &format!("  {} {}", message(language, "role"), text(&row["role_id"])),
            width,
        )?;
        // The terminal can wrap the row without inserting a newline into the output.
        let window = escape_terminal_text(
            &format!("  {} {window}", message(language, "window")),
            false,
        );
        writeln!(output, "{window}").map_err(Failure::OutputFailed)?;
        let tasks = row["open_tasks"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if tasks.is_empty() {
            line(
                &mut output,
                &format!("  {} —", message(language, "open")),
                width,
            )?;
        }
        for task in tasks {
            line(
                &mut output,
                &format!(
                    "  {} {}{}",
                    message(language, "open"),
                    crate::formation::task_display_id(text(&task["task_id"])),
                    if task["has_result"] == true {
                        " [Result]"
                    } else {
                        ""
                    }
                ),
                width,
            )?;
        }
        let report = &row["latest_report"];
        if detailed.is_some() {
            let detail = if report.is_null() {
                "—".into()
            } else {
                format!(
                    "{} [{}] {}",
                    text(&report["kind"]),
                    message(
                        language,
                        if report["task_state"] == "open" {
                            "state-open"
                        } else {
                            text(&report["task_state"])
                        }
                    ),
                    crate::formation::task_display_id(text(&report["task_id"]))
                )
            };
            line(
                &mut output,
                &format!("  {} {detail}", message(language, "report")),
                width,
            )?;
            if !row["latest_cancellation"].is_null() {
                line(
                    &mut output,
                    &format!(
                        "  {} {}",
                        message(language, "cancellation"),
                        crate::formation::task_display_id(text(
                            &row["latest_cancellation"]["task_id"]
                        ))
                    ),
                    width,
                )?;
            }
        } else if report["task_state"] == "open" {
            line(
                &mut output,
                &format!(
                    "  {} {} {}",
                    message(language, "report"),
                    text(&report["kind"]),
                    crate::formation::task_display_id(text(&report["task_id"])),
                ),
                width,
            )?;
        }
        let obs = &row["observation"];
        let evidence = if obs["availability"] == "available" {
            let age = obs["age_ms"].as_u64().map_or_else(
                || message(language, "unknown"),
                |ms| format!("{}s", ms / 1000),
            );
            format!(
                "{}; {}; {} {age}",
                obs["activity"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| message(language, "unknown")),
                message(language, text(&obs["continuity"])),
                message(language, "received")
            )
        } else {
            format!(
                "{} ({})",
                message(language, "no-observation"),
                text(&obs["reason"])
            )
        };
        line(
            &mut output,
            &format!("  {} {evidence}", message(language, "observation")),
            width,
        )?;
        if obs["delivery_reason"] == "codex_thread_missing" {
            line(
                &mut output,
                &message(language, "codex-thread-missing"),
                width,
            )?;
        }
    }
    let Some(context) = detailed else {
        return line(&mut output, &message(language, "compact-guidance"), width);
    };
    line(&mut output, &message(language, "guidance"), width)?;
    if cfg!(windows) {
        if context.member.is_some() {
            line(&mut output, &message(language, "template"), width)?;
            let command = format!(
                "azami task read TASK_ID --team={}",
                quote_powershell_word(context.run)
            );
            writeln!(
                output,
                "{}",
                with_server_origin(context.origin, &command, true)
            )
            .map_err(Failure::OutputFailed)?;
        }
        let inspect = if context.member.is_some() {
            "azami member show"
        } else {
            "azami pane list"
        };
        return writeln!(
            output,
            "{}",
            with_server_origin(context.origin, inspect, true)
        )
        .map_err(Failure::OutputFailed);
    }
    if context.member.is_some() {
        line(&mut output, &message(language, "template"), width)?;
        // Break only between arguments so the displayed shell example is copyable.
        for part in [
            format!("AZAMI_SERVER_URL={} \\", quote_shell_word(context.origin)),
            "azami task read TASK_ID \\".into(),
            format!("  --team={}", quote_shell_word(context.run)),
        ] {
            writeln!(output, "{part}").map_err(Failure::OutputFailed)?;
        }
    }
    // Shell arguments may exceed the display width: never insert data into them.
    writeln!(
        output,
        "AZAMI_SERVER_URL={} \\",
        quote_shell_word(context.origin)
    )
    .map_err(Failure::OutputFailed)?;
    writeln!(
        output,
        "{}",
        if context.member.is_some() {
            "azami member show"
        } else {
            "azami pane list"
        }
    )
    .map_err(Failure::OutputFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_client::{
        MemberStatusObservation, MemberStatusSeat, OpenTaskStatus, RunMemberStatus,
        StatusCancellation,
    };
    use clap::Parser;
    use unicode_width::UnicodeWidthStr;

    fn fixture() -> RunMemberOverview {
        RunMemberOverview {
            scope: "run".into(),
            members: (1..=8)
                .map(|i| RunMemberStatus {
                    member_id: format!("member-{i}"),
                    role_id: "cross-platform-installation-and-upgrade-reviewer".into(),
                    seat: Some(MemberStatusSeat {
                        node_id: "node:8b2c46e19f034d28a761c905de423ab7".into(),
                        pane_id: format!("pane:release-review-{i}"),
                        ..Default::default()
                    })
                    .into(),
                    open_tasks: if i == 4 {
                        vec![
                            OpenTaskStatus {
                                task_id: "task:a07e6d2fe4198b70981d0ac3e9c155e6".into(),
                                ..Default::default()
                            },
                            OpenTaskStatus {
                                task_id: "task:4bfb5930ba1f7cea1296bbcd4f85d67d".into(),
                                ..Default::default()
                            },
                        ]
                    } else {
                        vec![]
                    },
                    latest_cancellation: (i == 2 || i == 3)
                        .then(|| StatusCancellation {
                            task_id: format!("task:{i:032x}"),
                            sequence: 42,
                            ..Default::default()
                        })
                        .into(),
                    latest_report: (i == 2)
                        .then(|| StatusReport {
                            task_id: format!("task:{i:032x}"),
                            task_state: "canceled".into(),
                            member_id: "member-2".into(),
                            report_id: "report:question".into(),
                            kind: azami_client::ReportKind::Progress.into(),
                            ..Default::default()
                        })
                        .into(),
                    observation: Some(MemberStatusObservation {
                        available: i != 7,
                        continuity: if i == 6 { "stale" } else { "current" }.into(),
                        activity: (i != 8).then(|| if i == 3 { "blocked" } else { "idle" }.into()),
                        age_ms: Some(720_000),
                        received_at_unix_ms: Some(0),
                        reason: (i == 7).then(|| "not_observed".into()),
                        delivery_reason: (i == 4).then(|| "codex_thread_missing".into()),
                        ..Default::default()
                    })
                    .into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn eight_members_fit_both_widths_without_losing_identifiers() {
        let context = Context {
            run: "run:release-readiness-2026-12-14",
            member: Some("member-1"),
            origin: "http://127.0.0.1:9999",
        };
        let json = overview(Some(&fixture()), &context);
        for language in [Language::English, Language::Japanese] {
            for width in [80, 120] {
                let mut output = Vec::new();
                write(&json, None, &mut output, language, width).unwrap();
                let text = String::from_utf8(output).unwrap();
                assert!(text.lines().all(|line| line.width() <= width), "{text}");
                for i in 1..=8 {
                    assert!(text.contains(&format!("member-{i}")));
                }
                assert!(text.contains("task:a07e6d2fe4198b70981d0ac3e9c155e6"));
                assert!(text.contains("task:4bfb5930ba1f7cea1296bbcd4f85d67d"));
                assert!(!text.contains("task:00000000000000000000000000000002"));
                assert!(!text.contains("task:00000000000000000000000000000003"));
                assert!(text.contains(match language {
                    Language::English => "Delivery deferred.",
                    Language::Japanese => "配送を保留しました。",
                }));
            }
        }
        assert_eq!(
            json["members"][3]["observation"]["delivery_reason"],
            "codex_thread_missing"
        );
        assert_eq!(json["members"][3]["observation"]["activity"], "idle");
        assert!(json["members"][2]["observation"]["delivery_reason"].is_null());
        assert_eq!(json["members"][1]["open_tasks"], json!([]));
        assert_eq!(
            json["members"][1]["latest_report"]["task_state"],
            "canceled"
        );
        assert!(json["members"][2]["latest_report"].is_null());
        assert_eq!(
            json["members"][1]["latest_report"]["occurred_at"],
            "1970-01-01T00:00:00Z"
        );
    }

    #[test]
    fn window_shows_label_and_pane_without_the_full_node_id() {
        let context = Context {
            run: "run:seat-display",
            member: Some("member-1"),
            origin: "http://127.0.0.1:9999",
        };
        let node_id = "a".repeat(64);
        let mut status = fixture();
        status.members.truncate(2);
        for (row, (pane_id, name)) in status
            .members
            .iter_mut()
            .zip([("w1:p1", Some("build-box")), ("w1:p2", None)])
        {
            let seat = row.seat.as_option_mut().unwrap();
            seat.node_id.clone_from(&node_id);
            seat.pane_id = pane_id.into();
            seat.node_display_name = name.map(str::to_owned);
        }
        let json = overview(Some(&status), &context);

        for (language, label) in [(Language::English, "Window"), (Language::Japanese, "窓")] {
            let expected = [
                format!("  {label} build-box / w1:p1"),
                format!("  {label} {} / w1:p2", message(language, "unnamed-node")),
            ];
            for width in [72, 80, 120] {
                let mut output = Vec::new();
                write(&json, None, &mut output, language, width).unwrap();
                let text = String::from_utf8(output).unwrap();
                let seat_lines = text
                    .lines()
                    .filter(|line| line.starts_with(&format!("  {label} ")))
                    .collect::<Vec<_>>();
                assert_eq!(seat_lines, expected, "width {width}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn displayed_commands_preserve_long_shell_arguments() {
        let run = format!("run:{} with 'quotes'", "r".repeat(160));
        let origin = format!("https://{}.example.test", "h".repeat(100));
        let context = Context {
            run: &run,
            member: Some("member-1"),
            origin: &origin,
        };
        let json = overview(Some(&fixture()), &context);
        for language in [Language::English, Language::Japanese] {
            for width in [80, 120] {
                let mut output = Vec::new();
                write(&json, Some(&context), &mut output, language, width).unwrap();
                let text = String::from_utf8(output).unwrap();
                let commands = &text[text.find("AZAMI_SERVER_URL=").unwrap()..];
                // A shell function captures argv; no real CLI or service is invoked.
                let script = format!(
                    "azami() {{ printf '%s\\0' \"$AZAMI_SERVER_URL\" \"$@\"; }}\n{commands}"
                );
                let result = std::process::Command::new("sh")
                    .args(["-c", &script])
                    .output()
                    .unwrap();
                assert!(result.status.success());
                let words: Vec<_> = result
                    .stdout
                    .split(|byte| *byte == 0)
                    .filter(|word| !word.is_empty())
                    .map(|word| std::str::from_utf8(word).unwrap())
                    .collect();
                assert_eq!(
                    words,
                    [
                        origin.as_str(),
                        "task",
                        "read",
                        "TASK_ID",
                        &format!("--team={run}"),
                        origin.as_str(),
                        "member",
                        "show"
                    ]
                );
            }
        }
    }

    #[test]
    fn self_scope_is_explicit_and_commands_retain_origin_and_caller() {
        let mut fixture = fixture();
        fixture.scope = "self".into();
        fixture.members = vec![fixture.members.remove(2)];
        let context = Context {
            run: "run:with'quote",
            member: Some("member-3"),
            origin: "http://127.0.0.1:9999",
        };
        let json = overview_for_shell(Some(&fixture), &context, false);
        for language in [Language::English, Language::Japanese] {
            let mut output = Vec::new();
            write(&json, None, &mut output, language, 80).unwrap();
            let text = String::from_utf8(output).unwrap();
            assert!(text.contains(&message(language, "self")));
            assert!(!text.contains("member-2"));
        }
        let cmd = json["members"][0]["next_commands"][0].as_str().unwrap();
        assert!(cmd.starts_with("AZAMI_SERVER_URL='http://127.0.0.1:9999' azami task read"));
        assert!(cmd.contains("--team='run:with'\\''quote'"));
        assert!(
            crate::Cli::try_parse_from([
                "azami",
                "task",
                "read",
                "task:00000000000000000000000000000003",
                "--team",
                context.run,
            ])
            .is_ok()
        );
        assert!(crate::Cli::try_parse_from(["azami", "member", "show"]).is_ok());
        assert!(crate::Cli::try_parse_from(["azami", "pane", "list"]).is_ok());
        assert_eq!(overview(None, &context)["reason"], "unsupported");
        assert_eq!(
            overview(
                Some(&RunMemberOverview {
                    scope: "none".into(),
                    ..Default::default()
                }),
                &context
            )["reason"],
            "scope_restricted"
        );
        let operator = Context {
            member: None,
            ..context
        };
        assert_eq!(
            overview_for_shell(Some(&fixture), &operator, false)["members"][0]["next_commands"],
            json!(["AZAMI_SERVER_URL='http://127.0.0.1:9999' azami pane list"])
        );
    }
    #[test]
    fn restricted_member_details_have_a_plain_text_message_and_a_json_reason() {
        let context = Context {
            run: "run:ended",
            member: Some("member-1"),
            origin: "http://127.0.0.1:9999",
        };
        let value = overview(
            Some(&RunMemberOverview {
                scope: "none".into(),
                ..Default::default()
            }),
            &context,
        );
        assert_eq!(value["reason"], "scope_restricted");
        for (language, expected) in [
            (Language::English, "Member details are not shown here.\n"),
            (
                Language::Japanese,
                "Member の詳しい様子は、ここでは表示しません。\n",
            ),
        ] {
            let mut output = Vec::new();
            write(&value, None, &mut output, language, 80).unwrap();
            assert_eq!(String::from_utf8(output).unwrap(), expected);
        }
    }

    #[test]
    fn windows_status_commands_preserve_origin_scope_and_quoting() {
        let context = Context {
            run: "run:with'quote",
            member: Some("member-3"),
            origin: "https://server.example",
        };
        let mut data = fixture();
        data.members = vec![data.members.remove(2)];
        let overview = overview_for_shell(Some(&data), &context, true);
        let commands = overview["members"][0]["next_commands"].as_array().unwrap();
        let read = commands[0].as_str().unwrap();
        assert!(
            read.contains("$env:AZAMI_SERVER_URL = 'https://server.example'"),
            "{read}"
        );
        assert!(
            read.contains(
                "azami task read 'task:00000000000000000000000000000003' --team='run:with''quote'"
            ),
            "{read}"
        );
        assert!(
            commands
                .last()
                .unwrap()
                .as_str()
                .unwrap()
                .contains("azami member show")
        );
    }
}
