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
    notice: String,
}

#[derive(serde::Deserialize)]
struct Guidance {
    kind: String,
    id: String,
    args: Vec<String>,
}

fn parse(input: &str) -> Option<(&str, Guidance)> {
    let (instructions, reference) = input.rsplit_once("\n\n[azami-delivery:v3 ")?;
    let reference = reference.strip_suffix(']')?;
    if !hex_id(reference, 8) {
        return None;
    }
    let json = instructions.strip_prefix(
        "Azami reference only. Invoke azami with the exact argument array below.\n",
    )?;
    Some((reference, serde_json::from_str(json).ok()?))
}

pub(super) fn is_assignment_notice(input: &str) -> bool {
    is_task_notice(input)
        || signal_reference(input, "Azami Message ").is_some()
        || message_notice_id(input).is_some()
}

pub(crate) fn names_item(input: &str, kind: Kind, id: &str) -> bool {
    kind == Kind::Message && message_notice_id(input) == Some(id)
}

pub(crate) fn is_task_notice(input: &str) -> bool {
    signal_reference(input, "Azami Task ").is_some()
}

fn signal_reference<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let reference = input
        .strip_prefix(prefix)?
        .strip_prefix("(delivery ")?
        .strip_suffix(").")?;
    hex_id(reference, 8).then_some(reference)
}

fn message_notice_id(input: &str) -> Option<&str> {
    let id = input.strip_prefix("Azami Message ")?.strip_suffix('.')?;
    hex_id(id.strip_prefix("message:message-write-")?, 64).then_some(id)
}

fn hex_id(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn result(kind: Kind, id: &str, notice: String, response: Value) -> io::Result<Read> {
    let rows: Vec<&Value> = match kind {
        Kind::Message => response
            .pointer("/result/messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect(),
        Kind::Report => response
            .pointer("/result/reports")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect(),
        Kind::Task => response
            .pointer("/result/contexts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|context| context.pointer("/result/entries")?.as_array())
            .flatten()
            .collect(),
    };
    let reference_key = if kind == Kind::Message {
        "message_id"
    } else {
        "task_id"
    };
    let mut matched = rows
        .into_iter()
        .filter(|row| row[reference_key].as_str() == Some(id));
    let row = matched
        .next()
        .ok_or_else(|| io::Error::other("notice read did not return the referenced item"))?;
    if matched.next().is_some() {
        return Err(io::Error::other("notice read matched multiple items"));
    }
    let item_key = if kind == Kind::Report {
        "report_id"
    } else {
        reference_key
    };
    let body_key = if kind == Kind::Task {
        "summary"
    } else {
        "body"
    };
    Ok(Read {
        kind,
        id: row[item_key]
            .as_str()
            .ok_or_else(crate::peer::invalid)?
            .to_owned(),
        body: row[body_key]
            .as_str()
            .ok_or_else(crate::peer::invalid)?
            .to_owned(),
        response,
        notice,
    })
}

pub(super) async fn read(window: &Path, input: &str) -> io::Result<()> {
    let Some((reference, guidance)) = parse(input) else {
        return Ok(());
    };
    let id = guidance.id.as_str();
    if guidance.kind == "Status" {
        let args: &[&str] = if id.starts_with("start-unconfirmed:delivery:message:") {
            &["message", "list", "--undelivered"]
        } else {
            &["task", "list", "--json"]
        };
        if guidance.args != args {
            return Err(crate::peer::invalid());
        }
        // A status lookup is not evidence that the notification body arrived.
        let command = crate::peer::invoke_cli(
            &json!({"args":args,"json":args[0] != "task"}),
            None,
            &|_| {},
        )
        .await?;
        return if command["status"] == 0 {
            Ok(())
        } else {
            Err(crate::peer::invalid())
        };
    }
    let (kind, args): (_, &[&str]) = match guidance.kind.as_str() {
        "Message" => (Kind::Message, &["message", "read", "--", id]),
        "Task" => (Kind::Task, &["task", "list", "--json"]),
        "Report" => (Kind::Report, &["task", "read", "--", id]),
        _ => return Err(crate::peer::invalid()),
    };
    if guidance.args != args {
        return Err(crate::peer::invalid());
    }
    let command = crate::peer::invoke_cli(
        &json!({"args":args,"json":kind != Kind::Task}),
        None,
        &|_| {},
    )
    .await?;
    if command["status"] != 0 {
        return Err(io::Error::other(format!(
            "recipient could not read notice {reference}: {}",
            command["stderr"]
        )));
    }
    let response = serde_json::from_str(
        command["stdout"]
            .as_str()
            .ok_or_else(crate::peer::invalid)?,
    )?;
    let notice = if kind == Kind::Message
        && hex_id(id.strip_prefix("message:message-write-").unwrap_or(""), 64)
    {
        format!("Azami Message {id}.")
    } else {
        format!("Azami {} (delivery {reference}).", guidance.kind)
    };
    let read = result(kind, id, notice, response)?;
    let mut output = OpenOptions::new()
        .create(true)
        .append(true)
        .open(window.join(LOG))?;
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
    output
        .split_inclusive(|byte| *byte == b'\n')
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
        return Err(
            io::Error::other("the recipient read the delivered body more than once").into(),
        );
    }
    has_notice(inputs, read)
}

pub(crate) fn has_notice(inputs: &[String], read: &Read) -> crate::Result<bool> {
    crate::team::one_input(inputs.iter().filter(|input| **input == read.notice).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_matching_reference_and_one_read_prove_reference_delivery() -> crate::Result<()> {
        let body = "Private body marker";
        let id = format!("message:message-write-{}", "0".repeat(64));
        let notice = format!("Azami Message {id}.");
        let inputs = [notice.clone()];
        let check = |inputs: &[String], reads: &[Read]| {
            has_body(inputs, reads, Some(Kind::Message), Some(&id), body)
        };
        let response = json!({"result":{"messages":[{"message_id":id,"body":body}]}});
        let evidence = || result(Kind::Message, &id, notice.clone(), response.clone());
        assert!(!check(&inputs, &[])?);
        assert!(!check(&[], &[evidence()?])?);
        assert!(check(&inputs, &[evidence()?])?);
        assert!(check(&[notice.clone(), notice.clone()], &[evidence()?]).is_err());
        assert!(check(&inputs, &[evidence()?, evidence()?]).is_err());

        let guidance = json!({"kind":"Message","id":id,"args":["message","read","--",id]});
        let framed = format!(
            "Azami reference only. Invoke azami with the exact argument array below.\n{guidance}\n\n[azami-delivery:v3 1234abcd]"
        );
        let (reference, decoded) = parse(&framed).expect("structured guidance");
        assert_eq!(reference, "1234abcd");
        assert_eq!(decoded.id, id);
        assert!(parse(&notice).is_none());
        Ok(())
    }

    #[test]
    fn two_reports_for_one_task_keep_distinct_references() -> crate::Result<()> {
        let id = "task:explicit command";
        let first = "Azami Report (delivery 01234567).".to_owned();
        let next = "Azami Report (delivery 89abcdef).".to_owned();
        let first_report = json!({"result":{"reports":[{"task_id":id,"report_id":"report:first","body":"Progress"}]}});
        let next_report = json!({"result":{"reports":[{"task_id":id,"report_id":"report:next","body":"Result"}]}});
        let reads = [
            result(Kind::Report, id, first.clone(), first_report)?,
            result(Kind::Report, id, next.clone(), next_report)?,
        ];
        assert!(has_body(
            &[first.clone(), next.clone()],
            &reads,
            Some(Kind::Report),
            Some("report:next"),
            "Result"
        )?);
        assert!(!has_body(
            &[first],
            &reads,
            Some(Kind::Report),
            Some("report:next"),
            "Result"
        )?);
        assert!(
            has_body(
                &[next.clone(), next],
                &reads,
                Some(Kind::Report),
                Some("report:next"),
                "Result"
            )
            .is_err()
        );
        Ok(())
    }
}
