//! Observe the substitute's own authorized reads separately from USER_INPUT.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::Path,
};

use serde_json::{Value, json};
use tokio::net::UnixStream;

const LOG: &str = "notice-reads.jsonl";

pub(crate) use crate::team::NoticeKind as Kind;

#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Read {
    pub(crate) kind: Kind,
    pub(crate) id: String,
    pub(crate) body: String,
    pub(crate) response: Value,
}

fn parse(input: &str) -> Option<(Kind, &str)> {
    let (signal, instructions) = input.split_once(". ")?;
    let (kind, id) = signal_id(signal)?;
    let guidance = match kind {
        Kind::Message => format!("Read it with `azami message read {id}`."),
        Kind::Task => "Find it in `azami task list --json`.".into(),
        Kind::Report => format!("Read it with `azami task read {id}`."),
    };
    (instructions == guidance).then_some((kind, id))
}

pub(super) fn is_assignment_notice(input: &str) -> bool {
    matches!(notice(input.trim()), Some((Kind::Message | Kind::Task, _)))
}

pub(crate) fn names_item(input: &str, kind: Kind, id: &str) -> bool {
    notice(input.trim()) == Some((kind, id))
}

fn notice(input: &str) -> Option<(Kind, &str)> {
    let signal = if let Some((signal, _)) = input.split_once(". ") {
        signal
    } else {
        input.strip_suffix('.')?
    };
    signal_id(signal)
}

fn signal_id(signal: &str) -> Option<(Kind, &str)> {
    for (prefix, kind) in [
        ("Azami Message ", Kind::Message),
        ("Azami Task ", Kind::Task),
        ("Azami Report for Task ", Kind::Report),
    ] {
        let Some(rest) = signal.strip_prefix(prefix) else {
            continue;
        };
        let (id, identifier_prefix, length) = match kind {
            Kind::Message => (rest, "message:message-write-", 64),
            Kind::Task | Kind::Report => {
                let (id, delivery) = rest.strip_suffix(')')?.split_once(" (delivery ")?;
                if !hex_id(delivery, 8) {
                    return None;
                }
                (id, "task:assign-", 32)
            }
        };
        return hex_id(id.strip_prefix(identifier_prefix)?, length).then_some((kind, id));
    }
    None
}

fn hex_id(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn result(kind: Kind, reference: &str, response: Value) -> io::Result<Read> {
    let rows: Vec<&Value> = match kind {
        Kind::Message => response.pointer("/result/messages").and_then(Value::as_array).into_iter().flatten().collect(),
        Kind::Report => response.pointer("/result/reports").and_then(Value::as_array).into_iter().flatten().collect(),
        Kind::Task => response.pointer("/result/contexts").and_then(Value::as_array)
            .into_iter().flatten().filter_map(|context| context.pointer("/result/entries")?.as_array()).flatten().collect(),
    };
    let reference_key = if kind == Kind::Message { "message_id" } else { "task_id" };
    let mut matched = rows.into_iter().filter(|row| {
        row[reference_key].as_str() == Some(reference)
    });
    let row = matched.next().ok_or_else(|| io::Error::other("notice read did not return the referenced item"))?;
    if matched.next().is_some() {
        return Err(io::Error::other("notice read matched multiple items"));
    }
    let item_key = if kind == Kind::Report { "report_id" } else { reference_key };
    let body_key = if kind == Kind::Task { "summary" } else { "body" };
    Ok(Read {
        kind,
        id: row[item_key].as_str().ok_or_else(crate::peer::invalid)?.to_owned(),
        body: row[body_key].as_str().ok_or_else(crate::peer::invalid)?.to_owned(),
        response,
    })
}

pub(super) async fn read(window: &Path, input: &str) -> io::Result<()> {
    let Some((kind, reference)) = parse(input.trim()) else {
        return Ok(());
    };
    let args: &[&str] = match kind {
        Kind::Message => &["message", "read", reference],
        // task read exposes Reports. The assignment body is in task list.
        Kind::Task => &["task", "list"],
        Kind::Report => &["task", "read", reference],
    };
    let command = crate::peer::invoke_cli(&json!({"args":args}), None, &|_| {}).await?;
    if command["status"] != 0 {
        return Err(io::Error::other(format!("recipient could not read notice {reference}: {}", command["stderr"])));
    }
    let response = serde_json::from_str(command["stdout"].as_str().ok_or_else(crate::peer::invalid)?)?;
    let read = result(kind, reference, response)?;
    let mut output = OpenOptions::new().create(true).append(true).open(window.join(LOG))?;
    writeln!(output, "{}", serde_json::to_string(&read)?)?;
    UnixStream::connect(window.join("input.sock")).await?;
    Ok(())
}

pub(crate) fn observed(window: &Path) -> io::Result<Vec<Read>> {
    let output = match fs::read(window.join(LOG)) {
        Ok(output) => output,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    output.split_inclusive(|byte| *byte == b'\n')
        .take_while(|row| row.ends_with(b"\n"))
        .map(|row| serde_json::from_slice(row).map_err(Into::into))
        .collect()
}

/// Match the CLI output to the actual notice in the receiving window.
pub(crate) fn has_body(
    inputs: &[String],
    reads: &[Read],
    kind: Option<Kind>,
    id: Option<&str>,
    body: &str,
) -> crate::Result<bool> {
    let mut matching = reads.iter().filter(|read| {
        kind.is_none_or(|kind| read.kind == kind)
            && id.is_none_or(|id| read.id == id)
            && read.body == body
    });
    let Some(read) = matching.next() else {
        return Ok(false);
    };
    if matching.next().is_some() {
        return Err(io::Error::other("the recipient read the delivered body more than once").into());
    }
    has_notice(inputs, reads, read)
}

pub(crate) fn has_notice(inputs: &[String], reads: &[Read], read: &Read) -> crate::Result<bool> {
    let target = notice_target(read)?;
    let observed = inputs
        .iter()
        .filter(|input| parse(input.trim()) == Some((read.kind, target)))
        .count();
    if read.kind != Kind::Report {
        return crate::team::one_input(observed);
    }
    // Progress and Result notices for one Task have the same text. Count the
    // group, then let the caller check each distinct Report's exact body and ID.
    let mut expected = 0;
    for read in reads.iter().filter(|read| read.kind == Kind::Report) {
        expected += usize::from(notice_target(read)? == target);
    }
    Ok(observed == expected)
}

fn notice_target(read: &Read) -> io::Result<&str> {
    if read.kind != Kind::Report {
        return Ok(&read.id);
    }
    read.response.pointer("/result/reports").and_then(Value::as_array)
        .into_iter().flatten().find(|row| row["report_id"] == read.id)
        .and_then(|row| row["task_id"].as_str())
        .ok_or_else(crate::peer::invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_notice_alone_or_a_repeated_read_cannot_pass_the_delivery_check() -> crate::Result<()>
    {
        let body = "Private body marker";
        let id = format!("message:message-write-{}", "0".repeat(64));
        let signal = format!("Azami Message {id}.");
        let notice = format!("{signal} Read it with `azami message read {id}`.");
        assert_eq!(parse(&signal), None);
        assert_eq!(parse(&notice), Some((Kind::Message, id.as_str())));
        assert_eq!(parse(&format!("{notice}\n{body}")), None);
        let no_read = crate::team::wait_for_conversation_input(
            tokio::time::Instant::now() + std::time::Duration::from_secs(1),
            || {
                has_body(
                    std::slice::from_ref(&notice),
                    &[],
                    Some(Kind::Message),
                    Some(&id),
                    body,
                )
            },
            async || std::future::pending().await,
            || io::Error::other("the notice was seen but its body was not read"),
        )
        .await;
        assert!(
            no_read
                .unwrap_err()
                .to_string()
                .contains("body was not read")
        );

        let response = json!({"result":{"messages":[{"message_id":id,"body":body}]}});
        assert!(result(Kind::Message, "00000000", response.clone()).is_err());
        let evidence = result(Kind::Message, &id, response.clone())?;
        let evidence = [evidence];
        assert!(has_body(
            std::slice::from_ref(&notice),
            &evidence,
            Some(Kind::Message),
            Some(&id),
            body
        )?);
        assert!(!has_body(
            &[],
            &evidence,
            Some(Kind::Message),
            Some(&id),
            body
        )?);
        assert!(
            has_body(
                &[notice.clone(), notice.clone()],
                &evidence,
                Some(Kind::Message),
                Some(&id),
                body
            )
            .is_err()
        );
        let duplicate = [
            result(Kind::Message, &id, response.clone())?,
            result(Kind::Message, &id, response)?,
        ];
        assert!(has_body(&[notice], &duplicate, Some(Kind::Message), Some(&id), body).is_err());
        Ok(())
    }

    #[test]
    fn an_assignment_and_a_report_use_different_read_evidence() -> crate::Result<()> {
        let id = "task:assign-0123456789abcdef0123456789abcdef";
        let report = "report:result";
        let assigned = json!({"result":{"contexts":[{"result":{"entries":[{"task_id":id,"summary":"Do the work"}]}}]}});
        let reported = json!({"result":{"reports":[{"task_id":id,"report_id":report,"body":"Finished the work"}]}});
        let evidence = [
            result(Kind::Task, id, assigned)?,
            result(Kind::Report, id, reported)?,
        ];
        let inputs = [
            format!("Azami Task {id} (delivery 01234567). Find it in `azami task list --json`."),
            format!(
                "Azami Report for Task {id} (delivery 89abcdef). Read it with `azami task read {id}`."
            ),
        ];
        assert!(has_body(
            &inputs,
            &evidence,
            Some(Kind::Task),
            Some(id),
            "Do the work"
        )?);
        assert!(has_body(
            &inputs,
            &evidence,
            Some(Kind::Report),
            Some(report),
            "Finished the work"
        )?);
        assert!(!has_body(
            &inputs,
            &evidence,
            Some(Kind::Task),
            Some(id),
            "Finished the work"
        )?);
        let duplicate_report = [inputs[1].clone(), inputs[1].clone()];
        assert!(!has_body(
            &duplicate_report,
            &evidence,
            Some(Kind::Report),
            Some(report),
            "Finished the work"
        )?);

        let mut evidence = Vec::from(evidence);
        let progress = json!({"result":{"reports":[{"task_id":id,"report_id":"report:progress","body":"Still working"}]}});
        evidence.push(result(Kind::Report, id, progress)?);
        assert!(has_body(
            &duplicate_report,
            &evidence,
            Some(Kind::Report),
            Some(report),
            "Finished the work"
        )?);
        assert!(has_body(
            &duplicate_report,
            &evidence,
            Some(Kind::Report),
            Some("report:progress"),
            "Still working"
        )?);
        assert!(!has_body(
            &inputs,
            &evidence,
            Some(Kind::Report),
            Some(report),
            "Finished the work"
        )?);
        Ok(())
    }
}
