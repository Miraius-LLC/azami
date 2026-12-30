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
    for (prefix, kind) in [
        ("Azami Message ", Kind::Message),
        ("Azami Task ", Kind::Task),
        ("Azami Report for Task ", Kind::Report),
    ] {
        let Some((reference, instructions)) = input.strip_prefix(prefix).and_then(|rest| rest.split_once(". ")) else {
            continue;
        };
        let expected = match kind {
            Kind::Message => format!("Read it with `azami message read {reference}`."),
            Kind::Task => "Find it in `azami task list --json`.".into(),
            Kind::Report => format!("Read it with `azami task read {reference}`."),
        };
        if !reference.is_empty()
            && reference.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-'))
            && instructions == expected
        {
            return Some((kind, reference));
        }
    }
    None
}

pub(super) fn is_assignment_notice(input: &str) -> bool {
    matches!(parse(input.trim()), Some((Kind::Message | Kind::Task, _)))
}

pub(crate) fn names_item(input: &str, kind: Kind, id: &str) -> bool {
    parse(input.trim()).is_some_and(|(actual, reference)| {
        actual == kind && matches_reference(kind, reference, id)
    })
}

fn matches_reference(kind: Kind, reference: &str, full: &str) -> bool {
    let (prefix, digits) = match kind {
        Kind::Message => ("message:message-write-", 64),
        Kind::Task | Kind::Report => ("task:assign-", 32),
    };
    full == reference
        || reference.len() == 8
            && full.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.len() == digits
                    && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && suffix.starts_with(reference)
            })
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
        row[reference_key].as_str().is_some_and(|id| matches_reference(kind, reference, id))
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
    let args = match kind {
        Kind::Message => ["message", "read", reference],
        // task read exposes Reports. The assignment body is in task list.
        Kind::Task => ["task", "list", "--all"],
        Kind::Report => ["task", "read", reference],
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

/// Empty observations and a notice with no authorized read never satisfy a body check.
pub(crate) fn has_body(
    reads: &[Read],
    kind: Option<Kind>,
    id: Option<&str>,
    body: &str,
) -> crate::Result<bool> {
    crate::team::one_input(reads.iter().filter(|read| {
        kind.is_none_or(|kind| read.kind == kind)
            && id.is_none_or(|id| read.id == id)
            && read.body == body
    }).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_notice_alone_or_a_repeated_read_cannot_pass_the_delivery_check() -> crate::Result<()> {
        let reference = "1234abcd";
        let notice = "Azami Message 1234abcd. Read it with `azami message read 1234abcd`.";
        let body = "Private body marker";
        let id = format!("message:message-write-{reference}{}", "0".repeat(56));
        assert_eq!(parse(notice), Some((Kind::Message, reference)));
        assert_eq!(parse(&format!("{notice}\n{body}")), None);
        let no_read = crate::team::wait_for_conversation_input(
            tokio::time::Instant::now() + std::time::Duration::from_secs(1),
            || has_body(&[], Some(Kind::Message), Some(&id), body),
            async || std::future::pending().await,
            || io::Error::other("the notice was seen but its body was not read"),
        ).await;
        assert!(no_read.unwrap_err().to_string().contains("body was not read"));

        let response = json!({"result":{"messages":[{"message_id":id,"body":body}]}});
        assert!(result(Kind::Message, "00000000", response.clone()).is_err());
        let evidence = result(Kind::Message, reference, response.clone())?;
        assert!(has_body(&[evidence], Some(Kind::Message), Some(&id), body)?);
        let duplicate = [result(Kind::Message, reference, response.clone())?,
                         result(Kind::Message, reference, response)?];
        assert!(has_body(&duplicate, Some(Kind::Message), Some(&id), body).is_err());
        Ok(())
    }

    #[test]
    fn an_assignment_and_a_report_use_different_read_evidence() -> crate::Result<()> {
        let id = "task:assign-fixture";
        let report = "report:result";
        let assigned = json!({"result":{"contexts":[{"result":{"entries":[{"task_id":id,"summary":"Do the work"}]}}]}});
        let reported = json!({"result":{"reports":[{"task_id":id,"report_id":report,"body":"Finished the work"}]}});
        let evidence = [result(Kind::Task, id, assigned)?, result(Kind::Report, id, reported)?];
        assert!(has_body(&evidence, Some(Kind::Task), Some(id), "Do the work")?);
        assert!(has_body(&evidence, Some(Kind::Report), Some(report), "Finished the work")?);
        assert!(!has_body(&evidence, Some(Kind::Task), Some(id), "Finished the work")?);
        Ok(())
    }
}
