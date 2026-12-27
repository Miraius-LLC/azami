use super::*;

impl Failure {
    pub(super) fn contextual_terminal_report(
        &self,
        language: Language,
    ) -> Option<FailureReport<'_>> {
        if let Self::PendingPaneList(error) = self {
            let mut report = error.terminal_report(language);
            report.next_commands = vec!["azami pane list"];
            return Some(report);
        }
        if let Self::HookSettings {
            failure,
            provider,
            cause,
            partial,
        } = self
        {
            let mut report = failure.terminal_report(language);
            let (line, column) = match cause {
                crate::hook_settings::SettingsFailure::Json { line, column } => {
                    (line.to_string(), column.to_string())
                }
                _ => (String::new(), String::new()),
            };
            let values = [
                ("provider", MessageValue::Text(provider)),
                ("line", MessageValue::Text(&line)),
                ("column", MessageValue::Text(&column)),
            ];
            let message =
                crate::formation::render_run_message(language, cause.message_key(), &values)
                    .unwrap_or_else(|| format!("{provider}: {cause}."));
            report.message = if *partial {
                let updated = product_message(language, "cli-error-hook-settings-conflict-partial")
                    .unwrap_or_else(|| "The Claude Code settings were updated.".into());
                format!("{updated} {message}")
            } else {
                message
            };
            if let crate::hook_settings::SettingsFailure::Read(error)
            | crate::hook_settings::SettingsFailure::WriteIo(error) = cause
            {
                report.message.push_str(&format!(" {error}."));
            }
            return Some(report);
        }
        if let Self::SelectedMember { run, member, error } = self {
            let mut report = error.terminal_report(language);
            if let Self::RunWrite {
                error:
                    ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable,
                subcommand: "start",
                ..
            } = &**error
            {
                report.message.push(' ');
                report.message.push_str(&crate::diagnostics::render(
                    language,
                    "cli-error-team-create-inspect-owner",
                    &[],
                ));
            }
            report.actor = Some(
                serde_json::json!({"mode":"member", "selection":"selected", "team_id":run, "member_id":member}),
            );
            return Some(report);
        }
        if let Self::CoordinatorRecoveryNeedsMove(error) = self {
            let mut report = error.terminal_report(language);
            report.message.push(' ');
            report.message.push_str(&crate::diagnostics::render(
                language,
                "cli-error-coordinator-recovery-needs-move",
                &[],
            ));
            report.next_commands.push("azami member move --help");
            return Some(report);
        }
        if let Self::SameCommandRetry {
            error,
            command,
            original_stdin,
        } = self
        {
            let mut report = error.terminal_report(language);
            if report.code == "delivery_input_unresolved" {
                report.retry_same_command = Some(command);
                return Some(report);
            }
            if report.code == "delivery_input_lease_active" {
                report.next_commands = vec![command];
                return Some(report);
            }
            let key = if *original_stdin {
                "cli-error-retry-same-command-stdin"
            } else {
                "cli-error-retry-same-command"
            };
            if let Some(message) =
                product_message(language, key).or_else(|| product_message(Language::English, key))
            {
                report.message = message;
            }
            report.retry_same_command = Some(command);
            return Some(report);
        }
        if let Self::SelectedActor { mode, error } = self {
            let mut report = error.terminal_report(language);
            report.actor = Some(serde_json::json!({"mode": mode}));
            return Some(report);
        }
        if let Self::TaskWaitContext {
            error,
            observed_progress,
            next_cursor,
            rejected_task,
            resume,
        } = self
        {
            let mut report = error.terminal_report(language);
            report.observed_progress = Some(observed_progress);
            report.next_cursor = Some(next_cursor);
            if let Some((task, remaining)) = rejected_task.as_deref() {
                report.failed_task_id = Some(task);
                report.next_commands = remaining.iter().map(String::as_str).collect();
                let key = if remaining.is_some() {
                    "cli-task-wait-remove-rejected"
                } else {
                    "cli-task-wait-last-rejected"
                };
                if let Some(guidance) = crate::output::product_message(language, key) {
                    report.message.push(' ');
                    report.message.push_str(&guidance);
                }
            } else if let Some(resume) = resume
                && matches!(
                    report.code,
                    "client_member_credential_rejected"
                        | "team_actor_required"
                        | "member_selection_no_match"
                        | "member_pane_unseated"
                )
            {
                report.next_commands.push(resume);
            }
            return Some(report);
        }
        None
    }
}
