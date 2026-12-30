//! Read-only Task report observation and invocation-local resume cursors.
use std::{collections::BTreeMap, fmt::Write as _, io::Write};

use azami_client::{ListAssignmentReportsResponse, ReportKind};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::{Failure, Language, MemberArgs, SuccessReport, quote_command_word, write_json};

#[derive(Args)]
pub struct TaskWaitArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    /// Select Tasks by full ID or eight hex digits.
    #[arg(value_name = "TASK")]
    pub tasks: Vec<String>,
    /// Overall deadline in seconds. Cancelled Tasks without reports can time out.
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: u64,
    /// Also return on unseen progress; this does not mean the Task is complete.
    #[arg(short = 'p', long)]
    pub progress: bool,
    /// Resume from next_cursor, or use 0 to start from the beginning.
    #[arg(long)]
    pub after: Option<String>,
}

impl TaskWaitArgs {
    pub fn open_wait_command(&self, cursor: Option<&str>, json: bool) -> String {
        self.wait_command(std::iter::empty(), cursor, json, cfg!(windows))
    }

    fn wait_command<'a>(
        &self,
        targets: impl Iterator<Item = &'a str>,
        cursor: Option<&str>,
        json: bool,
        windows: bool,
    ) -> String {
        let mut command = if json {
            "azami --json task wait"
        } else {
            "azami task wait"
        }
        .to_owned();
        for target in targets {
            command.push(' ');
            command.push_str(&quote_command_word(target));
        }
        if !self.actor.run.is_empty() {
            command.push_str(&format!(" --team={}", quote_command_word(&self.actor.run)));
        }
        command.push_str(&format!(" --timeout={}", self.timeout));
        if self.progress {
            command.push_str(" --progress");
        }
        if let Some(cursor) = cursor {
            command.push(' ');
            command.push_str(&after_argument(cursor, windows));
        }
        command
    }

    pub fn task_list_command(&self, json: bool) -> String {
        let list = if json {
            "azami --json task list"
        } else {
            "azami task list"
        };
        if self.actor.run.is_empty() {
            list.to_owned()
        } else {
            format!("{list} --team={}", quote_command_word(&self.actor.run))
        }
    }

    pub fn open_wait_timeout(&self, has_open: Option<bool>, json: bool) -> Failure {
        self.open_wait_failure(Failure::TaskWaitTimeout {
            command: self.open_wait_command(self.after.as_deref(), json),
            open: Some(has_open),
            task_list: self.task_list_command(json),
        })
    }

    pub fn open_wait_failure(&self, error: Failure) -> Failure {
        match &self.after {
            Some(cursor) => Failure::TaskWaitContext {
                error: Box::new(error),
                observed_progress: Vec::new(),
                rejected_task: None,
                next_cursor: cursor.clone(),
                resume: None,
            },
            None => error,
        }
    }

    fn open_cursor(&self, actor: &MemberArgs, sequence: i64) -> OpenCursor {
        OpenCursor {
            version: 2,
            team: actor.run.clone(),
            member: actor.as_member.clone(),
            progress: self.progress,
            sequence,
        }
    }

    /// Decode the continuation scoped to the selected Team, Member and filter.
    /// # Errors
    /// Returns an argument diagnostic when the cursor has a different scope.
    pub fn open_wait_after(&self, actor: &MemberArgs) -> Result<i64, Failure> {
        let Some(raw) = self.after.as_deref() else {
            return Ok(0);
        };
        if raw == "0" {
            return Ok(0);
        }
        serde_json::from_str::<OpenCursor>(raw)
            .ok()
            .filter(|cursor| {
                cursor.sequence >= 0 && *cursor == self.open_cursor(actor, cursor.sequence)
            })
            .map(|cursor| cursor.sequence)
            .ok_or(Failure::OpenTaskWaitCursor)
    }

    /// Render one Report and the available next commands.
    /// # Errors
    /// Returns an output failure if writing fails.
    pub fn write_open_match(
        &self,
        reply: azami_client::formation_entry::OpenTaskWait,
        mut output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        let report = reply
            .report
            .into_option()
            .ok_or(Failure::InvalidArguments)?;
        let kind = match report.kind.as_known() {
            Some(ReportKind::Result) => "result",
            Some(ReportKind::Progress) => "progress",
            _ => {
                return Err(Failure::MemberConnection(
                    azami_client::ClientError::ProtocolIncompatible,
                ));
            }
        };
        let sequence = i64::try_from(report.sequence).map_err(|_| Failure::InvalidArguments)?;
        let cursor = serde_json::to_string(&self.open_cursor(&self.actor, sequence))
            .expect("cursor serialization is infallible");
        let matched = TaskProgress {
            task_id: report.assignment_id,
            member_id: report.member_id,
            report_id: report.report_id,
            sequence: report.sequence,
            previous_sequence: reply.previous_sequence,
            kind,
        };
        let next = self.open_wait_command(Some(&cursor), json);
        let close = (kind == "result").then(|| {
            format!(
                "azami task close {} --team={}",
                quote_command_word(&matched.task_id),
                quote_command_word(&self.actor.run)
            )
        });
        let actions = close
            .iter()
            .map(|command| ("cli-task-wait-review-and-close", command))
            .chain(std::iter::once(("cli-task-wait-read-on", &next)));
        self.write_report(
            &matched, report.body.as_deref(), &mut output, json, language,
            || serde_json::json!({
                "next_cursor": cursor,
                "next_commands": actions.clone().map(|(_, command)| command).collect::<Vec<_>>(),
            }),
        )?;
        if !json {
            for (label, command) in actions {
                let label = crate::diagnostics::render(language, label, &[]);
                writeln!(output, "{label}\n{command}").map_err(Failure::OutputFailed)?;
            }
        }
        Ok(())
    }

    fn write_report<T: Serialize>(
        &self,
        matched: &TaskProgress,
        body: Option<&str>,
        mut output: impl Write,
        json: bool,
        language: Language,
        extra: impl FnOnce() -> T,
    ) -> Result<(), Failure> {
        let (body, read_command) = wait_body(matched, body, &self.actor.run, json);
        if json {
            #[derive(Serialize)]
            struct Report<'a, T> {
                #[serde(flatten)]
                matched: &'a TaskProgress,
                body: Option<std::borrow::Cow<'a, str>>,
                body_read_command: Option<String>,
                #[serde(flatten)]
                extra: T,
            }
            let result = Report {
                matched,
                body,
                body_read_command: read_command,
                extra: extra(),
            };
            return write_json(output, &SuccessReport { result }).map_err(Failure::OutputFailed);
        }
        write_metadata(&mut output, matched, language)?;
        write_wait_body(output, body, read_command.as_deref(), language)
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct OpenCursor {
    version: u8,
    team: String,
    member: String,
    progress: bool,
    sequence: i64,
}

pub(crate) fn after_argument(cursor: &str, windows: bool) -> String {
    if !windows || cursor == "0" {
        return format!("--after={}", quote_command_word(cursor));
    }

    // Legacy native argument passing splits spaces and strips JSON quotes.
    let mut argument = String::from("--after=");
    let mut in_string = false;
    let mut chars = cursor.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_string = !in_string;
                argument.push(ch);
            }
            '\\' if in_string => match chars.next() {
                Some('"') => argument.push_str(r"\u0022"),
                Some('\\') => argument.push_str(r"\u005c"),
                escaped => {
                    argument.push('\\');
                    argument.extend(escaped);
                }
            },
            ch if in_string && ch.is_whitespace() => {
                write!(argument, r"\u{:04x}", u32::from(ch)).expect("writing to String succeeds");
            }
            ' ' | '\t' | '\r' | '\n' => {}
            ch => argument.push(ch),
        }
    }
    format!(
        r#"({}.Replace('"', $(if ($PSNativeCommandArgumentPassing -in 'Windows','Standard') {{'"'}} else {{'\"'}})))"#,
        crate::quote_powershell_word(&argument)
    )
}

fn wait_body<'a>(
    matched: &TaskProgress,
    body: Option<&'a str>,
    team: &str,
    json: bool,
) -> (Option<std::borrow::Cow<'a, str>>, Option<String>) {
    let body = body.map(|text| {
        if json {
            std::borrow::Cow::Borrowed(text)
        } else {
            std::borrow::Cow::Owned(super::formation::escape_terminal_text(text, true))
        }
    });
    let oversized = body.as_deref().is_some_and(|text| {
        if json {
            serde_json::to_string(text).is_ok_and(|encoded| encoded.len() > 64 * 1024)
        } else {
            text.len() > 64 * 1024
        }
    });
    let read_command = oversized.then(|| {
        format!(
            "azami task read {} --team={} --page-token={}",
            quote_command_word(&matched.task_id),
            quote_command_word(team),
            matched.previous_sequence
        )
    });
    (body.filter(|_| !oversized), read_command)
}

fn write_wait_body(
    mut output: impl Write,
    body: Option<std::borrow::Cow<'_, str>>,
    read_command: Option<&str>,
    language: Language,
) -> Result<(), Failure> {
    let fallback = || crate::diagnostics::render(language, "cli-task-report-no-body", &[]);
    let text = read_command
        .map(std::borrow::Cow::Borrowed)
        .or(body)
        .unwrap_or_else(|| std::borrow::Cow::Owned(fallback()));
    write!(output, "{text}").map_err(Failure::OutputFailed)?;
    if !text.ends_with('\n') {
        writeln!(output).map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    version: u8,
    run: String,
    member: String,
    consumed: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskProgress {
    pub task_id: String,
    pub member_id: String,
    pub report_id: String,
    pub sequence: u64,
    #[serde(skip)]
    pub previous_sequence: u64,
    pub kind: &'static str,
}

#[derive(Clone, Default)]
struct ReportPosition {
    next_page: Option<String>,
    last_sequence: u64,
}

/// State advances only through consumed records, never through unread pages.
pub struct TaskWaitState {
    pub args: TaskWaitArgs,
    cursor: Cursor,
    pages: Vec<ReportPosition>,
    next: usize,
    observed: BTreeMap<String, TaskProgress>,
}

impl TaskWaitState {
    /// Validate all caller input before preparing credentials or reading reports.
    ///
    /// # Errors
    /// Returns invalid arguments for malformed or cross-actor cursors.
    pub fn new(mut args: TaskWaitArgs) -> Result<Self, Failure> {
        let mut unique = Vec::new();
        for task in &args.tasks {
            if !unique.contains(task) {
                unique.push(task.clone());
            }
        }
        args.tasks = unique;
        if args.timeout == 0 {
            return Err(Failure::InvalidArguments);
        }
        let cursor = match args
            .after
            .as_deref()
            .filter(|raw| *raw != "0" && !args.tasks.is_empty())
        {
            Some(raw) if raw.len() <= 65536 => {
                let cursor: Cursor =
                    serde_json::from_str(raw).map_err(|_| Failure::OpenTaskWaitCursor)?;
                if cursor.version != 1
                    || cursor.run != args.actor.run
                    || cursor.member != args.actor.as_member
                {
                    return Err(Failure::OpenTaskWaitCursor);
                }
                cursor
            }
            Some(_) => return Err(Failure::OpenTaskWaitCursor),
            None => Cursor {
                version: 1,
                run: args.actor.run.clone(),
                member: args.actor.as_member.clone(),
                consumed: BTreeMap::new(),
            },
        };
        let mut state = Self {
            pages: vec![ReportPosition::default(); args.tasks.len()],
            args,
            cursor,
            next: 0,
            observed: BTreeMap::new(),
        };
        state
            .cursor
            .consumed
            .retain(|task, _| state.args.tasks.contains(task));
        Ok(state)
    }

    pub fn batch_request(
        &self,
        limit: usize,
    ) -> azami_client::formation_entry::ReadWaitReportBatch {
        use azami_client::formation_entry::{ReadWaitReportBatch, WaitReportVisit};
        let count = (self.pages.len() - self.next).min(limit);
        let visits = (self.next..self.next + count)
            .map(|index| {
                let position = &self.pages[index];
                let page_token = match position.next_page.as_deref() {
                    Some(token) if !token.is_empty() => token.to_owned(),
                    _ if position.last_sequence != 0 => position.last_sequence.to_string(),
                    _ => String::new(),
                };
                WaitReportVisit {
                    task_id: self.args.tasks[index].clone(),
                    page_token,
                    ..Default::default()
                }
            })
            .collect();
        ReadWaitReportBatch {
            team_id: self.args.actor.run.clone(),
            visits,
            ..Default::default()
        }
    }

    /// A full sweep ends just before the first target is visited again.
    pub fn at_sweep_boundary(&self) -> bool {
        self.next == 0
    }

    pub fn current_task(&self) -> &str {
        &self.args.tasks[self.next]
    }

    /// Unvisited targets and unfinished pages must be drained before backing off.
    pub fn has_unread_pages(&self) -> bool {
        self.pages.iter().any(|page| {
            page.next_page
                .as_ref()
                .is_none_or(|token| !token.is_empty())
        })
    }

    pub fn cursor(&self) -> String {
        serde_json::to_string(&self.cursor).expect("cursor serialization is infallible")
    }

    pub fn observed(&self) -> Vec<TaskProgress> {
        self.observed.values().cloned().collect()
    }

    pub fn repeat_command(&self) -> String {
        self.wait_command(None, false)
    }

    fn wait_command(&self, excluded: Option<&str>, resume: bool) -> String {
        let cursor =
            (resume || self.args.progress || excluded.is_some() || self.args.after.is_some())
                .then(|| self.cursor());
        self.args.wait_command(
            self.args
                .tasks
                .iter()
                .map(String::as_str)
                .filter(|id| Some(*id) != excluded),
            cursor.as_deref(),
            false,
            cfg!(windows),
        )
    }

    /// Consume one fair page, stopping exactly at the selected report.
    ///
    /// # Errors
    /// Returns output errors without continuing reads.
    pub fn consume(
        &mut self,
        page: ListAssignmentReportsResponse,
        mut notices: impl Write,
        json: bool,
        language: Language,
    ) -> Result<Option<TaskProgress>, Failure> {
        let task = &self.args.tasks[self.next];
        let last_sequence = page.reports.last().map(|report| report.sequence);
        let mut prior = self.pages[self.next].last_sequence;
        for report in page.reports {
            let previous_sequence = std::mem::replace(&mut prior, report.sequence);
            let previous = self.cursor.consumed.get(task).copied().unwrap_or(0);
            let fresh = report.sequence > previous;
            let kind = match report.kind.as_known() {
                Some(ReportKind::Result) => "result",
                Some(ReportKind::Progress) => "progress",
                _ => continue,
            };
            let metadata = TaskProgress {
                task_id: task.clone(),
                member_id: report.member_id,
                report_id: report.report_id,
                sequence: report.sequence,
                previous_sequence,
                kind,
            };
            if kind == "result" || (fresh && self.args.progress) {
                return Ok(Some(metadata));
            }
            self.cursor
                .consumed
                .insert(task.clone(), previous.max(report.sequence));
            if kind == "progress" && fresh {
                self.observed.insert(task.clone(), metadata.clone());
                if !json {
                    if !self.args.progress {
                        write_metadata(&mut notices, &metadata, language)?;
                    }
                    writeln!(
                        notices,
                        "azami task read {} --team={} --history",
                        quote_command_word(task),
                        quote_command_word(&self.args.actor.run)
                    )
                    .map_err(Failure::OutputFailed)?;
                }
            }
        }
        // Advance the poll position only after consuming the entire page.
        // The public progress cursor can stop at an earlier match.
        let position = &mut self.pages[self.next];
        if let Some(sequence) = last_sequence {
            position.last_sequence = position.last_sequence.max(sequence);
        }
        position.next_page = Some(page.next_page_token);
        self.next = (self.next + 1) % self.args.tasks.len();
        Ok(None)
    }

    /// Advance the public cursor after the matching body read succeeds.
    pub fn accept_match(&mut self, matched: &TaskProgress) {
        let sequence = self
            .cursor
            .consumed
            .entry(matched.task_id.clone())
            .or_default();
        *sequence = (*sequence).max(matched.sequence);
        if matched.kind == "progress" {
            self.observed
                .insert(matched.task_id.clone(), matched.clone());
        }
    }

    /// Render a report observation, not a Task completion claim.
    ///
    /// # Errors
    /// Returns an output failure if writing fails.
    pub fn write_match(
        &self,
        matched: &TaskProgress,
        body: Option<&str>,
        mut output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        let unconfirmed = self
            .args
            .tasks
            .iter()
            .filter(|id| **id != matched.task_id)
            .collect::<Vec<_>>();
        self.args
            .write_report(matched, body, &mut output, json, language, || {
                serde_json::json!({
                    "unconfirmed_task_ids": unconfirmed,
                    "observed_progress": self.observed(),
                    "next_cursor": self.cursor(),
                })
            })?;
        if json {
            return Ok(());
        }
        for progress in self
            .observed
            .values()
            .filter(|p| p.report_id != matched.report_id)
        {
            write_metadata(&mut output, progress, language)?;
        }
        writeln!(
            output,
            "{}: {:?}\n{}",
            if language == Language::Japanese {
                "未確認"
            } else {
                "Unconfirmed"
            },
            unconfirmed,
            after_argument(&self.cursor(), cfg!(windows))
        )
        .map_err(Failure::OutputFailed)
    }

    pub fn failure(&self, error: Failure) -> Failure {
        Failure::TaskWaitContext {
            error: Box::new(error),
            observed_progress: self.observed(),
            next_cursor: self.cursor(),
            rejected_task: None,
            resume: Some(self.wait_command(None, true).into_boxed_str()),
        }
    }

    pub fn rejected(&self, error: Failure) -> Failure {
        let task = self.current_task();
        Failure::TaskWaitContext {
            error: Box::new(error),
            observed_progress: self.observed(),
            next_cursor: self.cursor(),
            rejected_task: Some(Box::new((
                task.to_owned(),
                (self.args.tasks.len() > 1).then(|| self.wait_command(Some(task), true)),
            ))),
            resume: None,
        }
    }
}

fn write_metadata(
    mut output: impl Write,
    report: &TaskProgress,
    language: Language,
) -> Result<(), Failure> {
    let key = if report.kind == "progress" {
        "cli-task-wait-progress"
    } else {
        "cli-task-wait-result"
    };
    let label =
        crate::output::product_message(language, key).unwrap_or_else(|| report.kind.to_owned());
    writeln!(
        output,
        "{label}: {:?} / {:?} / {:?}",
        crate::formation::task_display_id(&report.task_id),
        crate::formation::member_display_id(&report.member_id),
        report.report_id
    )
    .map_err(Failure::OutputFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_client::AssignmentReport;

    #[test]
    fn windows_wait_continuations_keep_names_in_one_native_argument() {
        let mut args = state(false, None).args;
        args.actor.run = "run:example".into();
        for (name, encoded) in [
            ("lead", "lead"),
            ("A B", r"A\u0020B"),
            ("A'B", "A''B"),
            ("A\"B", r"A\u0022B"),
            ("A\\B", r"A\u005cB"),
            ("A%TEMP%$x", "A%TEMP%$x"),
            ("A \"'\\%TEMP% $x", r"A\u0020\u0022''\u005c%TEMP%\u0020$x"),
        ] {
            args.actor.as_member = name.into();
            let cursor = serde_json::to_string(&args.open_cursor(&args.actor, 10)).unwrap();
            let command = args.wait_command(std::iter::empty(), Some(&cursor), false, true);
            let lead = "azami task wait --team='run:example' --timeout=5 ('--after=";
            let tail = r#"'.Replace('"', $(if ($PSNativeCommandArgumentPassing -in 'Windows','Standard') {'"'} else {'\"'})))"#;
            let json = command
                .strip_prefix(lead)
                .unwrap()
                .strip_suffix(tail)
                .unwrap();
            assert!(
                json.contains(&format!(r#""member":"{encoded}""#)),
                "{command}"
            );
            args.after = Some(json.replace("''", "'"));
            assert_eq!(args.open_wait_after(&args.actor).unwrap(), 10);
            println!("{command}");
        }
        assert_eq!(after_argument("0", true), "--after='0'");
    }

    #[test]
    fn open_wait_outputs_results_and_timeouts_in_both_languages() {
        let mut args = state(false, None).args;
        args.tasks.clear();
        let reply = |kind| azami_client::formation_entry::OpenTaskWait {
            report: Some(report("task:a", 18, kind)).into(),
            has_open_tasks: true,
            ..Default::default()
        };
        for (language, close, empty) in [
            (
                Language::English,
                "After reviewing",
                "no readable open Tasks",
            ),
            (
                Language::Japanese,
                "結果を確認",
                "未完了の Task がありません",
            ),
        ] {
            let mut output = Vec::new();
            args.write_open_match(reply(ReportKind::Result), &mut output, false, language)
                .unwrap();
            let text = String::from_utf8(output).unwrap();
            assert!(text.contains(close));
            assert!(text.contains("azami task close 'task:a' --team='run:test'"));
            let timeout = args.open_wait_timeout(Some(false), false);
            let report = timeout.terminal_report(language);
            assert_eq!(report.exit_code, 7);
            assert!(report.message.contains(empty), "{report:?}");
            assert_eq!(report.next_commands.len(), 2);
            output = Vec::new();
            args.write_open_match(reply(ReportKind::Result), &mut output, true, language)
                .unwrap();
            let result: serde_json::Value = serde_json::from_slice(&output).unwrap();
            assert_eq!(
                result["result"]["next_commands"][0],
                "azami task close 'task:a' --team='run:test'"
            );
            assert!(result["result"].get("unconfirmed_task_ids").is_none());
            let cursor = result["result"]["next_cursor"].as_str().unwrap();
            args.after = Some(cursor.to_owned());
            let timeout = args.open_wait_timeout(Some(true), true);
            let report = timeout.terminal_report(language);
            assert!(report.retry_safe);
            assert_eq!(report.next_cursor, Some(cursor));
            assert!(report.next_commands[0].ends_with(&after_argument(cursor, cfg!(windows))));
            assert_eq!(
                report.next_commands[1],
                "azami --json task list --team='run:test'"
            );
            args.after = None;
        }
        args.progress = true;
        let mut output = Vec::new();
        args.write_open_match(
            reply(ReportKind::Progress),
            &mut output,
            true,
            Language::English,
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        let result = &json["result"];
        assert_eq!(result["kind"], "progress");
        assert_eq!(result["next_commands"].as_array().unwrap().len(), 1);
        assert!(
            result["next_commands"][0]
                .as_str()
                .unwrap()
                .contains("--after")
        );
        args.after = Some(result["next_cursor"].as_str().unwrap().to_owned());
        assert_eq!(args.open_wait_after(&args.actor).unwrap(), 18);
        let rejected = args.open_wait_failure(Failure::OpenTaskWaitCoordinator);
        let failure = rejected.report();
        assert_eq!(failure.code, "team_actor_required");
        assert_eq!(failure.next_cursor, args.after.as_deref());
        args.progress = false;
        assert!(matches!(
            args.open_wait_after(&args.actor),
            Err(Failure::OpenTaskWaitCursor)
        ));
    }

    fn state(progress: bool, after: Option<String>) -> TaskWaitState {
        TaskWaitState::new(TaskWaitArgs {
            actor: MemberArgs {
                run: "run:test".into(),
                as_member: "lead".into(),
            },
            tasks: vec!["task:a".into(), "task:b".into(), "task:a".into()],
            timeout: 5,
            progress,
            after,
        })
        .unwrap()
    }
    fn report(task: &str, sequence: u64, kind: ReportKind) -> AssignmentReport {
        AssignmentReport {
            assignment_id: task.into(),
            report_id: format!("report:{sequence}"),
            member_id: "member:one".into(),
            sequence,
            kind: kind.into(),
            body: None,
            ..Default::default()
        }
    }
    fn page(reports: Vec<AssignmentReport>, next: &str) -> ListAssignmentReportsResponse {
        ListAssignmentReportsResponse {
            reports,
            next_page_token: next.into(),
            ..Default::default()
        }
    }
    #[test]
    fn progress_match_remains_visible_when_resumed_before_body_success() {
        let mut first = state(true, None);
        let entries = || page(vec![report("task:a", 10, ReportKind::Progress)], "");
        let selected = first
            .consume(entries(), std::io::sink(), true, Language::English)
            .unwrap()
            .unwrap();
        let mut resumed = state(true, Some(first.cursor()));
        let again = resumed
            .consume(entries(), std::io::sink(), true, Language::English)
            .unwrap()
            .unwrap();
        assert_eq!(selected.report_id, again.report_id);
    }

    #[test]
    fn matching_progress_is_printed_once() {
        let mut state = state(true, None);
        let mut notices = Vec::new();
        let matched = state
            .consume(
                page(vec![report("task:a", 10, ReportKind::Progress)], ""),
                &mut notices,
                false,
                Language::English,
            )
            .unwrap()
            .unwrap();
        let mut output = Vec::new();
        state
            .write_match(&matched, None, &mut output, false, Language::English)
            .unwrap();
        assert!(!String::from_utf8(notices).unwrap().contains("report:10"));
        assert_eq!(
            String::from_utf8(output)
                .unwrap()
                .matches("report:10")
                .count(),
            1
        );
    }

    #[test]
    fn unread_pages_include_unvisited_targets_and_other_targets_backlog() {
        let mut state = state(false, None);
        assert!(state.has_unread_pages());
        state
            .consume(page(vec![], ""), std::io::sink(), true, Language::Japanese)
            .unwrap();
        assert!(state.has_unread_pages());
        state
            .consume(
                page(vec![], "next"),
                std::io::sink(),
                true,
                Language::Japanese,
            )
            .unwrap();
        assert!(state.has_unread_pages());
        state
            .consume(page(vec![], ""), std::io::sink(), true, Language::Japanese)
            .unwrap();
        assert!(state.has_unread_pages());
        state
            .consume(page(vec![], ""), std::io::sink(), true, Language::Japanese)
            .unwrap();
        assert!(!state.has_unread_pages());
    }

    #[test]
    fn resumes_between_calls_without_skipping_unread_page_or_other_task() {
        let mut first = state(true, None);
        let matched = first
            .consume(
                page(
                    vec![
                        report("task:a", 10, ReportKind::Progress),
                        report("task:a", 11, ReportKind::Progress),
                    ],
                    "opaque",
                ),
                Vec::new(),
                true,
                Language::English,
            )
            .unwrap()
            .unwrap();
        assert_eq!(matched.sequence, 10);
        first.accept_match(&matched);
        let mut second = state(true, Some(first.cursor()));
        let matched = second
            .consume(
                page(
                    vec![
                        report("task:a", 10, ReportKind::Progress),
                        report("task:a", 11, ReportKind::Progress),
                        report("task:a", 12, ReportKind::Progress),
                    ],
                    "",
                ),
                Vec::new(),
                true,
                Language::English,
            )
            .unwrap()
            .unwrap();
        assert_eq!(matched.sequence, 11);
        second.accept_match(&matched);
        let mut third = state(true, Some(second.cursor()));
        assert!(
            third
                .consume(
                    page(
                        vec![
                            report("task:a", 10, ReportKind::Progress),
                            report("task:a", 11, ReportKind::Progress)
                        ],
                        ""
                    ),
                    Vec::new(),
                    true,
                    Language::English
                )
                .unwrap()
                .is_none()
        );
        let matched = third
            .consume(
                page(vec![report("task:b", 3, ReportKind::Progress)], ""),
                Vec::new(),
                true,
                Language::English,
            )
            .unwrap()
            .unwrap();
        assert_eq!(matched.sequence, 3);
    }
    #[test]
    fn default_ignores_progress_and_gives_other_target_a_turn() {
        let mut waiting = state(false, None);
        assert!(
            waiting
                .consume(
                    page(
                        vec![report("task:a", 1, ReportKind::Progress)],
                        "opaque-next"
                    ),
                    Vec::new(),
                    true,
                    Language::English
                )
                .unwrap()
                .is_none()
        );
        assert_eq!(waiting.batch_request(1).visits[0].task_id, "task:b");
        let matched = waiting
            .consume(
                page(vec![report("task:b", 2, ReportKind::Result)], "unread"),
                Vec::new(),
                true,
                Language::English,
            )
            .unwrap()
            .unwrap();
        let mut output = Vec::new();
        waiting
            .write_match(&matched, None, &mut output, true, Language::English)
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(json["result"]["kind"], "result");
        assert_eq!(
            json["result"]["unconfirmed_task_ids"],
            serde_json::json!(["task:a"])
        );
        assert_eq!(
            json["result"]["observed_progress"][0]["report_id"],
            "report:1"
        );
        assert!(json["result"]["body"].is_null());
    }
    #[test]
    fn opaque_pages_are_reused_and_old_progress_not_renotified() {
        let mut waiting = state(false, None);
        let mut notices = Vec::new();
        waiting
            .consume(
                page(
                    vec![report("task:a", 5, ReportKind::Progress)],
                    "opaque-next",
                ),
                &mut notices,
                false,
                Language::English,
            )
            .unwrap();
        waiting
            .consume(page(vec![], ""), &mut notices, false, Language::English)
            .unwrap();
        assert_eq!(waiting.batch_request(1).visits[0].page_token, "opaque-next");
        let size = notices.len();
        waiting
            .consume(
                page(vec![report("task:a", 5, ReportKind::Progress)], ""),
                &mut notices,
                false,
                Language::English,
            )
            .unwrap();
        assert_eq!(size, notices.len());
        waiting
            .consume(page(vec![], ""), &mut notices, false, Language::English)
            .unwrap();
        assert_eq!(waiting.batch_request(1).visits[0].page_token, "5");
    }
    #[test]
    fn later_page_result_and_malformed_cursors() {
        let mut waiting = state(false, None);
        waiting
            .consume(page(vec![], "opaque"), Vec::new(), true, Language::English)
            .unwrap();
        waiting
            .consume(page(vec![], ""), Vec::new(), true, Language::English)
            .unwrap();
        assert_eq!(waiting.batch_request(1).visits[0].page_token, "opaque");
        let matched = waiting
            .consume(
                page(vec![report("task:a", 9, ReportKind::Result)], ""),
                Vec::new(),
                true,
                Language::Japanese,
            )
            .unwrap()
            .unwrap();
        let mut text = Vec::new();
        waiting
            .write_match(&matched, None, &mut text, false, Language::Japanese)
            .unwrap();
        assert!(String::from_utf8(text).unwrap().contains("結果"));
        for raw in [
            "not-json".to_owned(),
            "x".repeat(65537),
            r#"{"version":2,"run":"run:test","member":"lead","consumed":{}}"#.to_owned(),
        ] {
            let mut args = state(false, None).args;
            args.after = Some(raw);
            assert!(matches!(
                TaskWaitState::new(args),
                Err(Failure::OpenTaskWaitCursor)
            ));
        }
    }

    #[test]
    fn rejects_wrong_actor_cursor_and_preserves_failure_classification() {
        let waiting = state(false, None);
        let mut args = state(true, Some(waiting.cursor())).args;
        args.actor.run = "run:other".into();
        assert!(matches!(
            TaskWaitState::new(args),
            Err(Failure::OpenTaskWaitCursor)
        ));
        let failure = waiting.failure(Failure::task_wait_timeout(waiting.repeat_command()));
        let report = failure.report();
        assert_eq!(report.code, "task_wait_timeout");
        assert_eq!(report.exit_code, 7);
        assert!(report.retry_safe);
        assert!(report.next_cursor.is_some());
        assert!(report.next_commands.contains(&"azami task list"));
        let failure = waiting.failure(Failure::MemberConnection(
            azami_client::ClientError::MemberCredentialRejected,
        ));
        assert_eq!(
            failure.report().code,
            Failure::MemberConnection(azami_client::ClientError::MemberCredentialRejected)
                .report()
                .code
        );
    }
}
