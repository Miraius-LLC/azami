//! Read-only Task report observation and invocation-local resume cursors.
use std::{collections::BTreeMap, io::Write};

use azami_client::{ListAssignmentReportsRequest, ListAssignmentReportsResponse, ReportKind};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::{Failure, Language, MemberArgs, SuccessReport, quote_shell_word, write_json};

#[derive(Args)]
pub struct TaskWaitArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    #[arg(required_unless_present = "task_option", value_name = "TASK")]
    pub tasks: Vec<String>,
    #[arg(long = "task", value_name = "TASK", num_args = 1.., action = clap::ArgAction::Append)]
    pub task_option: Vec<String>,
    /// Overall deadline in seconds. Cancelled Tasks without reports can time out.
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: u64,
    /// Also return on unseen progress; this does not mean the Task is complete.
    #[arg(long)]
    pub progress: bool,
    /// Resume from next_cursor, suppressing consumed Progress. Results always match.
    #[arg(long)]
    pub after: Option<String>,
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
        if args.tasks.is_empty() || args.timeout == 0 {
            return Err(Failure::InvalidArguments);
        }
        let cursor = match &args.after {
            Some(raw) if raw.len() <= 65536 => {
                let cursor: Cursor =
                    serde_json::from_str(raw).map_err(|_| Failure::InvalidArguments)?;
                if cursor.version != 1
                    || cursor.run != args.actor.run
                    || cursor.member != args.actor.as_member
                {
                    return Err(Failure::InvalidArguments);
                }
                cursor
            }
            Some(_) => return Err(Failure::InvalidArguments),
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

    pub fn request(&self) -> ListAssignmentReportsRequest {
        self.page_request(self.next)
    }

    pub fn batch_request(
        &self,
        limit: usize,
    ) -> azami_client::formation_entry::ReadWaitReportBatch {
        use azami_client::formation_entry::{ReadWaitReportBatch, WaitReportVisit};
        let count = (self.pages.len() - self.next).min(limit);
        let visits = (0..count)
            .map(|offset| {
                let request = self.page_request(self.next + offset);
                WaitReportVisit {
                    task_id: request.assignment_id,
                    page_token: request.page_token,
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

    fn page_request(&self, index: usize) -> ListAssignmentReportsRequest {
        let position = &self.pages[index];
        let page_token = match position.next_page.as_deref() {
            Some(token) if !token.is_empty() => token.to_owned(),
            _ if position.last_sequence != 0 => position.last_sequence.to_string(),
            _ => String::new(),
        };
        ListAssignmentReportsRequest {
            run_id: self.args.actor.run.clone(),
            assignment_id: self.args.tasks[index].clone(),
            page_token,
            page_size: 100,
            ..Default::default()
        }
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
        format!(
            "azami task wait {} --team={} --timeout={}{}{}",
            self.args
                .tasks
                .iter()
                .filter(|id| Some(id.as_str()) != excluded)
                .map(|id| quote_shell_word(id))
                .collect::<Vec<_>>()
                .join(" "),
            quote_shell_word(&self.args.actor.run),
            self.args.timeout,
            if self.args.progress {
                " --progress"
            } else {
                ""
            },
            if resume || self.args.progress || excluded.is_some() || self.args.after.is_some() {
                format!(" --after={}", quote_shell_word(&self.cursor()))
            } else {
                String::new()
            }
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
                        "azami task read {} --team={}",
                        quote_shell_word(task),
                        quote_shell_word(&self.args.actor.run)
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
        // The inline limit applies to rendered text. Task read can still show
        // the original body when escaping makes it too large for wait.
        const INLINE_BYTES: usize = 64 * 1024;
        let rendered = body.map(|text| super::formation::escape_terminal_text(text, true));
        let oversized = body.is_some_and(|text| {
            if json {
                serde_json::to_string(text).is_ok_and(|encoded| encoded.len() > INLINE_BYTES)
            } else {
                rendered
                    .as_ref()
                    .is_some_and(|text| text.len() > INLINE_BYTES)
            }
        });
        let read_command = oversized.then(|| {
            format!(
                "azami task read {} --team={} --page-size=1 --page-token={}",
                quote_shell_word(&matched.task_id),
                quote_shell_word(&self.args.actor.run),
                matched.previous_sequence
            )
        });
        if json {
            return write_json(output, &SuccessReport { result: serde_json::json!({"task_id": matched.task_id, "member_id": matched.member_id, "report_id": matched.report_id, "kind": matched.kind, "sequence": matched.sequence, "unconfirmed_task_ids": unconfirmed, "observed_progress": self.observed(), "next_cursor": self.cursor(), "body": body.filter(|_| !oversized), "body_read_command": read_command}) }).map_err(Failure::OutputFailed);
        }
        write_metadata(&mut output, matched, language)?;
        if let Some(command) = read_command {
            writeln!(output, "{command}").map_err(Failure::OutputFailed)?;
        } else if let Some(text) = rendered {
            write!(output, "{text}").map_err(Failure::OutputFailed)?;
            if !text.ends_with('\n') {
                writeln!(output).map_err(Failure::OutputFailed)?;
            }
        } else {
            let message =
                super::formation::render_run_message(language, "cli-task-report-no-body", &[])
                    .unwrap_or_else(|| "Report body is unavailable.".to_owned());
            writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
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
            "{}: {:?}\n--after={}",
            if language == Language::Japanese {
                "未確認"
            } else {
                "Unconfirmed"
            },
            unconfirmed,
            quote_shell_word(&self.cursor())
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
            rejected_task: Some((
                task.to_owned(),
                (self.args.tasks.len() > 1).then(|| self.wait_command(Some(task), true)),
            )),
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
        report.task_id, report.member_id, report.report_id
    )
    .map_err(Failure::OutputFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_client::AssignmentReport;

    fn state(progress: bool, after: Option<String>) -> TaskWaitState {
        TaskWaitState::new(TaskWaitArgs {
            task_option: Vec::new(),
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
        assert_eq!(waiting.request().assignment_id, "task:b");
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
        assert_eq!(waiting.request().page_token, "opaque-next");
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
        assert_eq!(waiting.request().page_token, "5");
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
        assert_eq!(waiting.request().page_token, "opaque");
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
                Err(Failure::InvalidArguments)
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
            Err(Failure::InvalidArguments)
        ));
        let failure = waiting.failure(Failure::TaskWaitTimeout {
            command: waiting.repeat_command(),
        });
        let report = failure.report();
        assert_eq!(report.code, "task_wait_timeout");
        assert_eq!(report.exit_code, 7);
        assert!(report.retry_safe);
        assert!(report.next_cursor.is_some());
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
