use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

use azami_client::{
    ClientError, MemberBindingFailure, RecoveryAction,
    code_enrollment::{CodeEnrollmentError, Refusal as CodeEnrollmentRefusal},
};
use azami_i18n::{Language, MessageValue};
use serde::Serialize;
use thiserror::Error;

use crate::catalog::cached_product_catalog;
use crate::output::product_message;

/// The Operator form that a seat-dependent read can offer.
#[derive(Clone, Copy, Debug)]
pub enum OperatorRead {
    TeamList,
    PaneList,
    TeamShow,
    MemberList,
    MemberShow,
}

impl OperatorRead {
    const fn next_command(self) -> &'static str {
        match self {
            Self::TeamList => "azami team list --operator",
            Self::PaneList => "azami pane list --operator",
            Self::TeamShow => "azami team show --help",
            Self::MemberList => "azami member list --help",
            Self::MemberShow => "azami member show --help",
        }
    }

    const fn message_key(self) -> &'static str {
        match self {
            Self::TeamList | Self::PaneList => "cli-read-unseated-operator",
            Self::TeamShow | Self::MemberList => "cli-read-unseated-operator-team",
            Self::MemberShow => "cli-read-unseated-operator-member",
        }
    }
}

/// Failures while exporting or resolving provisioned TLS trust.
#[derive(Clone, Copy, Debug, Error)]
pub enum TrustFailure {
    #[error("the server origin must use HTTPS")]
    Origin,
    #[error("the configured public CA could not be read")]
    Export,
    #[error("the trust export is unreadable or invalid")]
    Import,
    #[error("the provisioned Worker CA could not be saved")]
    Save,
    #[error("protected local state is unavailable on this platform")]
    ProtectedStorageUnsupported,
    #[error("the provisioned Worker CA could not be loaded")]
    Load,
}

impl TrustFailure {
    const fn classification(self) -> (&'static str, bool, &'static str, u8) {
        match self {
            Self::Origin => (
                "trust_origin_invalid",
                false,
                "azami server trust-export --help",
                2,
            ),
            Self::Export => (
                "trust_export_failed",
                false,
                "azami server trust-export --help",
                11,
            ),
            Self::Import => (
                "trust_import_invalid",
                false,
                "azami worker trust-import --help",
                11,
            ),
            Self::Save => (
                "trust_save_failed",
                true,
                "azami worker trust-import --help",
                74,
            ),
            Self::ProtectedStorageUnsupported => {
                protected_state_classification("azami worker trust-import --help")
            }
            Self::Load => (
                "trust_load_failed",
                false,
                "azami worker trust-import --help",
                11,
            ),
        }
    }
}

/// Failure categories shared by CLI commands.
#[derive(Debug, Error)]
#[error("{}", self.report().message)]
pub enum Failure {
    Reconnect {
        error: crate::member_current::ReconnectFailure,
        no_response: bool,
        command: String,
        next: Vec<String>,
    },
    LocalProtectedStateUnsupported {
        next_command: &'static str,
    },
    CodeEnrollment {
        error: CodeEnrollmentError,
        next: String,
        approving: bool,
    },
    Enrollment {
        error: EnrollmentFailure,
        next: String,
    },
    Message(Box<crate::team_messages::MessageFailure>),
    MessageLookupWithWriteInput,
    AgentLaunch {
        diagnostic: String,
    },
    TeamNameInvalid {
        subcommand: &'static str,
    },
    TeamNameNotFound {
        operator: bool,
    },
    TeamNameAmbiguous {
        candidates: String,
    },
    TeamTargetIdRequired {
        inspect: String,
    },
    TeamRenameAuthorityLost {
        inspect: String,
    },

    #[error("Member IDs self and coordinator are reserved.")]
    ReservedMemberId,
    #[error("Provide a nonempty target using {flag}.")]
    MissingTarget {
        flag: &'static str,
        help: String,
    },
    #[error("The Team selector must be a name or an immutable Team ID.")]
    InvalidTeamSelector {
        help: String,
    },
    #[error("The positional target conflicts with {flag}.")]
    ConflictingTarget {
        flag: &'static str,
        help: String,
    },
    #[error("Task creation accepts its details in --summary.")]
    TaskCreateInput,

    #[error("No active Member seat matches the specified Team.")]
    ExplicitTeamSeatUnavailable {
        inspect: String,
    },
    MemberSelection(#[from] crate::member_selection::SelectionError),
    Trust(#[from] TrustFailure),
    #[error("This terminal has no verified Member seat for the read.")]
    UnseatedRead {
        missing_pane: bool,
        operator_read: OperatorRead,
    },
    #[error("The server rejected the Operator token supplied on standard input.")]
    PairingOperatorTokenRejected,
    #[error("The Operator token supplied on standard input could not be sent.")]
    OperatorTokenInvalid {
        reference: bool,
        next_command: &'static str,
    },
    SelectedMember {
        run: String,
        member: String,
        error: Box<Failure>,
    },
    CoordinatorRecoveryNeedsOwner(Box<Failure>),
    SelectedActor {
        mode: &'static str,
        error: Box<Failure>,
    },
    Service(ServiceFailure),
    TaskWaitTimeout {
        command: String,
        open: Option<(Option<bool>, String)>,
    },
    TaskWaitInterrupted,
    OpenTaskWaitCoordinator,
    OpenTaskWaitCursor,
    OpenTaskWaitUnsupported,
    TaskWaitReportsRead {
        error: ClientError,
        command: String,
    },
    TaskWaitContext {
        error: Box<Failure>,
        observed_progress: Vec<crate::task_wait::TaskProgress>,
        next_cursor: String,
        rejected_task: Option<Box<(String, Option<String>)>>,
        resume: Option<Box<str>>,
    },
    Skills(#[from] crate::skills::SkillsError),
    MemberAddRoleUnknown {
        inspect: String,
    },
    MemberAddRoleOccupied {
        inspect: String,
    },
    MemberAddRoleExists,
    MemberAddMixedModes,
    MemberAddMissingTarget,
    TaskSelection(crate::task_selection::SelectionError),
    ReadTaskAmbiguous {
        candidates: String,
    },
    ReadSeatAmbiguous {
        candidates: String,
    },
    TaskFullIdRequired {
        next: String,
    },
    InvalidArguments,
    ParseArguments(Box<crate::ParseDiagnostic>),
    MissingOperatorCredential,
    #[error("Could not save the Operator credential.")]
    OperatorCredentialSave {
        #[source]
        error: azami_config::CredentialError,
        resume: Option<String>,
    },
    #[error("Could not confirm removal of the Operator credential.")]
    OperatorCredentialForget(azami_config::CredentialRemoval),
    InvalidTaskCommandId,
    TaskIdPrefixRequired {
        help: String,
    },
    FormationFile(#[source] std::io::Error),
    InvalidFormation(#[source] azami_formation::FormationParseError),
    ReportInput,
    ReportInputUnreadable,
    ReportInputEncoding,
    InvalidTaskListCursor {
        restart: String,
    },
    InvalidTaskReportPageToken {
        restart: String,
    },
    InboxRead {
        error: ClientError,
        command: String,
    },
    TaskInputUnresolved {
        delivery_id: String,
        inspect_command: String,
        closing: bool,
    },
    TaskReportsRead {
        error: ClientError,
        command: String,
    },
    InvalidSeatingSelection {
        subcommand: &'static str,
    },
    SeatingObservationStale {
        subcommand: &'static str,
    },
    SeatingIdentityPending {
        subcommand: &'static str,
        seats: String,
    },
    MissingFormationServerOrigin,
    OperatorCreateOriginRequired {
        command: String,
    },
    InvalidConfiguration {
        diagnostic: String,
    },
    ServerFailed,
    LedgerUnavailable {
        cause: &'static str,
        retry_safe: bool,
        retry_command: Option<String>,
    },
    ServerListener {
        log_code: &'static str,
    },
    ServerMigrationRequired {
        migration_command: Option<String>,
    },
    ServerMigrationTimedOut {
        retry_command: Option<String>,
    },
    ServerMigrationBudgetInsufficient {
        retry_command: Option<String>,
    },
    ServerMigrationFailed {
        code: &'static str,
        recovery_action: &'static str,
    },
    LedgerReaderRegistrationTimedOut {
        budget_seconds: String,
        stage: &'static str,
        retry_command: Option<String>,
    },
    ReadinessCheckFailed {
        cause: Option<&'static str>,
        retry_command: String,
    },
    LedgerReaderRenewal {
        code: &'static str,
        stage: &'static str,
        check_command: String,
    },
    ReadinessStarting {
        retry_command: String,
    },
    Worker {
        error: ClientError,
        retry_command: Option<&'static str>,
    },
    EmptyWorkerInput {
        next_command: &'static str,
    },
    WorkerStdinUnreadable {
        next_command: &'static str,
    },
    WorkerInputEncoding {
        next_command: &'static str,
    },
    WorkerInputTooLong {
        next_command: &'static str,
    },
    WorkerPairingTerminalRequired,
    OperatorTokenInputCancelled {
        next_command: &'static str,
    },
    OperatorTokenInputFailed {
        next_command: &'static str,
    },
    WorkerPairingInterrupted,
    WorkerPairingOutcomeUnknown,
    WorkerRevocationInterrupted,
    WorkerRevocationOutcomeUnknown,
    InvalidWorkerNodeId,
    WorkerInputCancelled,
    WorkerInputFailed,
    WorkerEnrollmentInterrupted,
    WorkerEnrollmentOutcomeUnknown,
    WorkerReplacementRequired {
        previous: Vec<crate::worker_pairing::EnrollmentImpact>,
    },
    WorkerEnrollmentBusy,
    WorkerCredentialStore,
    WorkerEnrollmentMissing,
    WorkerSavedCredentialRejected,
    WorkerEnrollmentCredentialSaveFailed {
        node_id: String,
        revoke_command: String,
    },
    WorkerEnrollmentOriginSaveFailed {
        node_id: String,
        recover_command: String,
        #[source]
        error: std::io::Error,
    },
    WorkerOriginSaveFailed(#[source] std::io::Error),
    HookInstallFailed,
    CodexHookInstallFailedAfterClaude,
    HookUninstallFailed,
    CodexHookUninstallFailedAfterClaude,
    HookInstallConflict,
    HookOwnershipConflict {
        path: String,
    },
    CodexHookInstallConflictAfterClaude,
    HookUninstallConflict,
    CodexHookUninstallConflictAfterClaude,
    HookSettings {
        failure: Box<Self>,
        provider: &'static str,
        cause: crate::hook_settings::SettingsFailure,
        partial: bool,
    },
    OutputFailed(#[source] std::io::Error),
    #[error("Could not save the setup display language.")]
    SetupLanguageSave {
        path: Option<std::path::PathBuf>,
        #[source]
        source: std::io::Error,
    },
    #[error("Setup requires a terminal or explicit --yes.")]
    SetupTerminalRequired {
        next: String,
    },
    #[error("Setup input ended before the prompt was answered.")]
    SetupInputClosed {
        next: Option<String>,
    },
    #[error("The selected agent was not detected.")]
    SetupAgentUnavailable,
    #[error("The plugin setup operation failed.")]
    SetupPluginFailed {
        path: std::path::PathBuf,
        inspect: bool,
        next: String,
        reason_key: &'static str,
        detail: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("Could not save the plugin configuration.")]
    SetupPluginConfig {
        path: Option<std::path::PathBuf>,
        source: std::io::Error,
    },
    #[error("Some plugin skills were preserved.")]
    SetupPluginSkillCleanup {
        next: String,
    },
    #[error("Unknown plugin {id:?}.")]
    UnknownPlugin {
        id: String,
    },
    #[error("Plugin {id:?} is unavailable.")]
    PluginUnavailable {
        id: String,
    },
    #[error("The managed Worker reads {expected:?}, but this command would edit {current:?}.")]
    PluginWorkerConfigMismatch {
        current: std::path::PathBuf,
        expected: std::path::PathBuf,
        next: String,
    },
    #[error("Some setup components could not be checked or installed.")]
    SetupIncomplete {
        setup: Box<serde_json::Value>,
        next_commands: Vec<String>,
    },
    #[error("The recorded Message could not be displayed.")]
    MessageRecordedOutput {
        next: String,
        #[source]
        error: std::io::Error,
    },
    RecordedOutput {
        summary_key: &'static str,
        recorded_id: String,
        command_id: String,
        inspect: String,
        #[source]
        error: std::io::Error,
    },
    Client {
        error: ClientError,
        /// A caller-owned command that preserves the original intent and command ID.
        retry_command: Option<String>,
        inspect_command: Option<String>,
    },
    OperatorConnection(ClientError),
    ClientSelfRevocationUnknown {
        origin: String,
        credential_id: String,
        inspect: String,
    },
    MemberConnection(ClientError),
    MemberPreparationTimedOut {
        deadline: std::time::Instant,
    },
    ReportRetry {
        error: ClientError,
        retry_command: String,
    },
    ResultSeatBindingChanged {
        error: ClientError,
        command_id: String,
        inspect_command: String,
        retry_command: String,
    },
    ReportTooLarge {
        bytes: usize,
        retry_command: String,
    },
    TeamDirectoryCursor {
        restart: String,
    },
    RunWrite {
        error: ClientError,
        subcommand: &'static str,
        command_id: Option<String>,
        inspect_command: Option<String>,
    },
    SameCommandRetry {
        error: Box<Self>,
        command: String,
        original_stdin: bool,
    },
    RunStatus {
        error: ClientError,
        command: String,
    },
    RunEnd {
        error: Box<ClientError>,
        unconfirmed_correction_roles: Vec<String>,
        command_id: String,
        inspect_command: String,
        retry_command: String,
    },
    CheckFailed {
        next_command: String,
    },
    Timeout {
        retry_command: String,
    },
    ResourceExhausted {
        retry_command: String,
    },
}

/// The shared diagnostic record for terminal output and serialization.
#[derive(Debug, Serialize)]
pub struct FailureReport<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_progress: Option<&'a [crate::task_wait::TaskProgress]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_task_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unconfirmed_correction_roles: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_unseated_teams: Option<&'a [String]>,
    pub code: &'static str,
    pub message: String,
    /// A redacted reason within the public failure code, when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<&'static str>,
    /// Whether the failed operation is eligible for automatic retry.
    pub retry_safe: bool,
    /// Exact Command ID and input for a safe repeat of an uncertain write.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_same_command: Option<&'a str>,
    /// Suggested recovery commands. Their presence does not authorize automatic retry.
    pub next_commands: Vec<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<crate::Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<&'a serde_json::Value>,
    pub exit_code: u8,
    /// Typed manual recovery that cannot be expressed as a CLI command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_action: Option<&'static str>,
    /// Earliest server-confirmed time at which the input may be abandoned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abandon_after_unix_ms: Option<i64>,
    /// Delivery blocking a Task closure or cancellation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved_delivery_id: Option<&'a str>,
    /// Node confirmed enrolled by the server before a local save failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<&'a str>,
    /// Existing Worker registrations that need explicit replacement approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_enrollments: Option<&'a [crate::worker_pairing::EnrollmentImpact]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_removal: Option<azami_config::CredentialRemoval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keychain: Option<azami_config::MacKeychainDiagnostic>,
    #[serde(skip)]
    next_note: Option<String>,
    #[serde(skip)]
    terminal_message: Option<String>,
    #[serde(skip)]
    terminal_details: bool,
    #[serde(skip)]
    log_code: &'static str,
}

impl FailureReport<'_> {
    /// Specific server log classification, with the command code as the default.
    pub fn log_code(&self) -> &'static str {
        self.log_code
    }
}

impl Failure {
    /// Refuse a protected operation before it reads input or contacts the Server.
    ///
    /// # Errors
    /// Returns the typed platform refusal where protected storage is unsupported.
    pub fn require_local_protected_state(next_command: &'static str) -> Result<(), Self> {
        azami_config::require_protected_storage()
            .map_err(|_| Self::LocalProtectedStateUnsupported { next_command })
    }

    /// Recover a short Task selector using the original Team, when supplied.
    #[must_use]
    pub fn task_full_id_required(team: &str) -> Self {
        let next = if team.is_empty() {
            "azami member show".to_owned()
        } else {
            format!(
                "azami task list --team={} --all --json",
                crate::quote_shell_word(team)
            )
        };
        Self::TaskFullIdRequired { next }
    }

    pub fn task_wait_timeout(command: String) -> Self {
        Self::TaskWaitTimeout {
            command,
            open: None,
        }
    }

    /// Preserve the unknown-outcome classification while supplying an exact repeat.
    pub fn with_same_command_retry(self, command: String, original_stdin: bool) -> Self {
        if self.report().code != "client_outcome_unknown" {
            return self;
        }
        Self::SameCommandRetry {
            error: Box::new(self),
            command,
            original_stdin,
        }
    }

    /// Keep explicit Operator authority in recovery commands for Team operations.
    pub fn for_operator(mut self) -> Self {
        match &mut self {
            Self::RunWrite {
                inspect_command: Some(command),
                ..
            }
            | Self::RunStatus { command, .. }
            | Self::TaskInputUnresolved {
                inspect_command: command,
                ..
            } => {
                command.push_str(" --operator");
            }
            Self::RunEnd {
                inspect_command,
                retry_command,
                ..
            } => {
                inspect_command.push_str(" --operator");
                retry_command.push_str(" --operator");
            }
            _ => {}
        }
        Self::SelectedActor {
            mode: "operator",
            error: Box::new(self),
        }
    }

    /// Preserve the selected Member in inspection and exact-retry guidance.
    pub fn for_member(mut self, actor: &crate::MemberArgs) -> Self {
        let inspect = format!(
            "azami team show --team={}",
            crate::quote_shell_word(&actor.run)
        );
        match &mut self {
            Self::RunWrite {
                error: ClientError::OutcomeUnknown,
                subcommand: "report",
                ..
            } => {}
            Self::RunWrite {
                error,
                inspect_command: Some(command),
                ..
            } => {
                if error.code() == "assignment_already_closed" {
                    *command = format!(
                        "azami task list --team={} --all",
                        crate::quote_shell_word(&actor.run)
                    );
                }
            }
            Self::RunEnd {
                error,
                inspect_command,
                retry_command,
                ..
            } => {
                *inspect_command = if **error == ClientError::OutcomeUnknown {
                    format!("{retry_command} --reconcile")
                } else {
                    inspect
                };
            }
            _ => {}
        }
        Self::SelectedMember {
            run: actor.run.clone(),
            member: actor.as_member.clone(),
            error: Box::new(self),
        }
    }

    /// Classify the failure with the canonical English diagnostic.
    pub fn report(&self) -> FailureReport<'_> {
        self.terminal_report(Language::English)
    }

    /// Offer explicit Operator guidance for an absent seat on a supported read.
    #[must_use]
    pub fn for_operator_read(self, operator_read: OperatorRead) -> Self {
        let missing_pane = match self {
            Self::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::NoPaneContext,
            )) => true,
            Self::MemberSelection(crate::member_selection::SelectionError::NoMatch) => false,
            other => return other,
        };
        Self::UnseatedRead {
            missing_pane,
            operator_read,
        }
    }

    /// Localize terminal prose without changing the machine-readable classification.
    pub fn terminal_report(&self, language: Language) -> FailureReport<'_> {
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
            return report;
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
            return report;
        }
        if let Self::CoordinatorRecoveryNeedsOwner(error) = self {
            let mut report = error.terminal_report(language);
            report.message.push(' ');
            report.message.push_str(&crate::diagnostics::render(
                language,
                "cli-error-coordinator-recovery-needs-owner",
                &[],
            ));
            report.next_commands.push("azami member rebind --help");
            return report;
        }
        if let Self::SameCommandRetry {
            error,
            command,
            original_stdin,
        } = self
        {
            let mut report = error.terminal_report(language);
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
            return report;
        }
        if let Self::SelectedActor { mode, error } = self {
            let mut report = error.terminal_report(language);
            report.actor = Some(serde_json::json!({"mode": mode}));
            return report;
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
            return report;
        }
        let (code, retry_safe, next_command, exit_code) = match self {
            Self::SameCommandRetry { .. } => unreachable!("handled above"),
            Self::LocalProtectedStateUnsupported { next_command } => {
                protected_state_classification(next_command)
            }
            Self::Reconnect { error, .. } => (
                error.code(),
                error.retry_safe(),
                "azami member reconnect --help",
                5,
            ),
            Self::Message(error) => error.classification(),
            Self::MessageLookupWithWriteInput => {
                ("invalid_arguments", false, "azami message write --help", 2)
            }
            Self::TeamNameInvalid { subcommand } => (
                "invalid_arguments",
                false,
                formation_write_help(subcommand),
                2,
            ),
            Self::TeamNameNotFound { operator } => (
                "team_name_not_found",
                false,
                if *operator {
                    "azami team list --operator"
                } else {
                    "azami member show"
                },
                5,
            ),
            Self::TeamNameAmbiguous { .. } => {
                ("team_name_ambiguous", false, "azami member show", 5)
            }
            Self::TeamTargetIdRequired { inspect } => {
                ("team_target_id_required", false, inspect.as_str(), 2)
            }
            Self::TeamRenameAuthorityLost { inspect } => {
                ("seat_binding_changed", false, inspect.as_str(), 5)
            }
            Self::HookSettings { .. } => unreachable!("handled above"),
            Self::MissingTarget { help, .. } => ("missing_target", false, help.as_str(), 2),
            Self::InvalidTeamSelector { help } => ("invalid_arguments", false, help.as_str(), 2),
            Self::ConflictingTarget { help, .. } => ("conflicting_target", false, help.as_str(), 2),
            Self::TaskIdPrefixRequired { help } => {
                ("task_id_prefix_required", false, help.as_str(), 2)
            }
            Self::ReservedMemberId => ("reserved_member_id", false, "azami team create --help", 2),
            Self::TaskCreateInput => (
                "task_create_stdin_not_supported",
                false,
                "azami task create --help",
                2,
            ),
            Self::TaskFullIdRequired { next } => ("task_full_id_required", false, next.as_str(), 5),
            Self::ReadTaskAmbiguous { .. } => {
                ("task_selection_ambiguous", false, "azami task list", 2)
            }
            Self::ReadSeatAmbiguous { .. } => {
                ("member_selection_ambiguous", false, "azami member show", 2)
            }
            Self::TaskSelection(error) => (error.code(), false, "azami task list", 2),
            Self::MemberSelection(error) => (error.code(), false, "azami member show", 2),
            Self::UnseatedRead {
                missing_pane: true,
                operator_read,
            } => (
                "client_member_credential_rejected",
                false,
                operator_read.next_command(),
                15,
            ),
            Self::UnseatedRead {
                missing_pane: false,
                operator_read,
            } => (
                "member_selection_no_match",
                false,
                operator_read.next_command(),
                2,
            ),
            Self::PairingOperatorTokenRejected => (
                "client_authentication_failed",
                false,
                "azami worker pairing --help",
                12,
            ),
            Self::OperatorTokenInvalid { next_command, .. } => {
                ("client_authentication_failed", false, *next_command, 12)
            }
            Self::ExplicitTeamSeatUnavailable { inspect } => {
                ("member_selection_no_match", false, inspect.as_str(), 2)
            }
            Self::TaskWaitContext { .. }
            | Self::CoordinatorRecoveryNeedsOwner(_)
            | Self::SelectedActor { .. }
            | Self::SelectedMember { .. } => unreachable!(),
            Self::OpenTaskWaitCoordinator => {
                ("team_actor_required", false, "azami task wait --help", 6)
            }
            Self::OpenTaskWaitCursor => ("invalid_arguments", false, "azami task wait --help", 2),
            Self::OpenTaskWaitUnsupported => (
                "client_protocol_incompatible",
                false,
                "azami task wait --help",
                13,
            ),
            Self::TaskWaitTimeout { command, .. } => {
                ("task_wait_timeout", true, command.as_str(), 7)
            }
            Self::TaskWaitInterrupted => {
                ("task_wait_interrupted", true, "azami task wait --help", 130)
            }
            Self::Service(ServiceFailure::ActivationBusy) => {
                ("service_activation_busy", true, "azami worker install", 5)
            }
            Self::Service(error @ ServiceFailure::WorkerPathEmpty) => {
                (error.code(), false, "azami worker install", 5)
            }
            Self::Service(error @ ServiceFailure::ProviderUnavailable) => {
                (error.code(), false, "azami worker status", 5)
            }
            Self::Service(error @ ServiceFailure::ProviderTargetUnverified) => {
                (error.code(), false, "azami worker install --help", 5)
            }
            Self::Service(
                error @ (ServiceFailure::AdapterRestartRequired
                | ServiceFailure::AdapterStartFailed),
            ) => (error.code(), true, "azami worker restart", 5),
            Self::Service(error @ ServiceFailure::ReceiptSocketPathTooLong { .. }) => {
                (error.code(), false, "azami worker --help", 78)
            }
            Self::Service(error) => (error.code(), false, "azami worker status", 5),
            Self::MemberAddRoleExists => (
                "member_add_role_exists",
                false,
                "azami member add --help",
                5,
            ),
            Self::MemberAddRoleUnknown { inspect } => {
                ("member_add_role_unknown", false, inspect.as_str(), 2)
            }
            Self::MemberAddRoleOccupied { inspect } => {
                ("member_add_role_unavailable", false, inspect.as_str(), 2)
            }
            Self::MemberAddMixedModes => ("invalid_arguments", false, "azami member add --help", 2),
            Self::MemberAddMissingTarget => ("missing_target", false, "azami member add --help", 2),
            Self::CodeEnrollment { error, next, .. } => (
                error.code(),
                error.retry_safe(),
                next.as_str(),
                error.exit_code(),
            ),
            Self::Enrollment { error, next } => {
                let (code, retry, exit) = error.classify();
                (code, retry, next.as_str(), exit)
            }
            Self::InvalidArguments | Self::ParseArguments(_) => {
                ("invalid_arguments", false, "azami --help", 2)
            }
            Self::FormationFile(_) | Self::InvalidFormation(_) => {
                ("invalid_arguments", false, "azami team create --help", 2)
            }
            Self::ReportInput | Self::ReportInputUnreadable | Self::ReportInputEncoding => {
                ("invalid_arguments", false, "azami task write --help", 2)
            }
            Self::InvalidTaskCommandId => {
                ("invalid_arguments", false, "azami task create --help", 2)
            }
            Self::InvalidTaskListCursor { restart } => {
                ("invalid_task_list_cursor", false, restart.as_str(), 2)
            }
            Self::InvalidTaskReportPageToken { restart } => {
                ("invalid_task_report_page_token", false, restart.as_str(), 2)
            }
            Self::InboxRead { error, command } => {
                client_classification(*error, Some(command), |action| {
                    run_guidance(*error, action, "azami task list --help")
                })
            }
            Self::TaskInputUnresolved {
                inspect_command, ..
            } => (
                "delivery_input_unresolved",
                false,
                inspect_command.as_str(),
                5,
            ),
            Self::TaskWaitReportsRead { error, command } => {
                client_classification(*error, Some(command), |action| {
                    run_guidance(*error, action, "azami task wait --help")
                })
            }
            Self::TaskReportsRead { error, command } => {
                client_classification(*error, Some(command), |action| {
                    run_guidance(*error, action, "azami task read --help")
                })
            }
            Self::InvalidSeatingSelection { subcommand } => (
                "invalid_arguments",
                false,
                formation_write_help(subcommand),
                2,
            ),
            Self::SeatingObservationStale { subcommand } => (
                "target_observation_stale",
                false,
                formation_write_help(subcommand),
                5,
            ),
            Self::SeatingIdentityPending { subcommand, .. } => (
                "seat_identity_pending",
                false,
                formation_write_help(subcommand),
                5,
            ),
            Self::AgentLaunch { .. } => ("agent_launch_failed", false, "azami agent run --help", 1),
            Self::InvalidConfiguration { .. } | Self::MissingFormationServerOrigin => {
                ("invalid_configuration", false, "azami config explain", 78)
            }
            Self::OperatorCreateOriginRequired { command } => {
                ("invalid_configuration", false, command.as_str(), 78)
            }
            Self::ServerFailed | Self::ServerListener { .. } => {
                ("server_failed", false, "azami server --help", 1)
            }
            Self::LedgerUnavailable {
                retry_safe,
                retry_command,
                ..
            } => (
                "ledger_unavailable",
                *retry_safe && retry_command.is_some(),
                retry_command
                    .as_deref()
                    .filter(|_| *retry_safe)
                    .unwrap_or("azami server --help"),
                1,
            ),
            Self::ServerMigrationRequired { migration_command } => (
                "ledger_migration_required",
                false,
                migration_command
                    .as_deref()
                    .unwrap_or("azami server migrate --help"),
                1,
            ),
            Self::ServerMigrationTimedOut { retry_command }
            | Self::ServerMigrationBudgetInsufficient { retry_command } => (
                "ledger_migration_timeout",
                retry_command.is_some(),
                retry_command.as_deref().unwrap_or("azami server --help"),
                1,
            ),
            Self::ServerMigrationFailed { code, .. } => (*code, false, "azami server --help", 1),
            Self::LedgerReaderRegistrationTimedOut { retry_command, .. } => (
                "ledger_reader_registration_timeout",
                retry_command.is_some(),
                retry_command.as_deref().unwrap_or("azami server --help"),
                124,
            ),
            Self::Skills(error) => error.classification(),
            Self::HookInstallFailed | Self::CodexHookInstallFailedAfterClaude => (
                "hook_install_failed",
                false,
                "azami hooks install --help",
                1,
            ),
            Self::HookUninstallFailed | Self::CodexHookUninstallFailedAfterClaude => (
                "hook_uninstall_failed",
                false,
                "azami hooks uninstall --help",
                1,
            ),
            Self::HookOwnershipConflict { .. } => (
                "hook_settings_conflict",
                false,
                "azami hooks install --help",
                1,
            ),
            Self::HookInstallConflict | Self::CodexHookInstallConflictAfterClaude => (
                "hook_settings_conflict",
                false,
                "azami hooks install --help",
                1,
            ),
            Self::HookUninstallConflict | Self::CodexHookUninstallConflictAfterClaude => (
                "hook_settings_conflict",
                false,
                "azami hooks uninstall --help",
                1,
            ),
            Self::ReadinessCheckFailed { retry_command, .. } => {
                ("readiness_check_failed", true, retry_command.as_str(), 4)
            }
            Self::LedgerReaderRenewal {
                code,
                check_command,
                ..
            } => (*code, false, check_command.as_str(), 1),
            Self::ReadinessStarting { retry_command } => {
                ("readiness_starting", true, retry_command.as_str(), 16)
            }
            Self::Worker {
                error,
                retry_command,
            } => client_classification(*error, *retry_command, |action| match action {
                RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => "azami --version",
                RecoveryAction::RestoreEnrollment => "azami worker join --help",
                RecoveryAction::InspectConfiguration
                | RecoveryAction::RestoreMember
                | RecoveryAction::RetrySameOperation
                | RecoveryAction::InspectOutcome
                | RecoveryAction::InteractWithAgent => "azami worker --help",
            }),
            Self::WorkerCredentialStore => (
                "invalid_configuration",
                false,
                "azami worker join --help",
                78,
            ),
            Self::WorkerEnrollmentMissing | Self::WorkerSavedCredentialRejected => (
                ClientError::AuthenticationFailed.code(),
                false,
                "azami worker join --help",
                ClientError::AuthenticationFailed.exit_code(),
            ),
            Self::WorkerEnrollmentCredentialSaveFailed { revoke_command, .. } => (
                "worker_credential_save_failed",
                false,
                revoke_command.as_str(),
                78,
            ),
            Self::WorkerEnrollmentOriginSaveFailed {
                recover_command, ..
            } => (
                "worker_origin_save_failed",
                false,
                recover_command.as_str(),
                78,
            ),
            Self::WorkerOriginSaveFailed(_) => (
                "worker_origin_save_failed",
                false,
                "azami worker recover --help",
                78,
            ),
            Self::WorkerEnrollmentInterrupted => (
                "worker_enrollment_interrupted",
                false,
                "azami worker revoke --help",
                130,
            ),
            Self::WorkerEnrollmentOutcomeUnknown => client_classification(
                ClientError::OutcomeUnknown,
                None,
                |_| "azami worker revoke --help",
            ),
            Self::WorkerReplacementRequired { .. } => (
                "worker_replacement_required",
                false,
                "azami worker join --help",
                78,
            ),
            Self::WorkerEnrollmentBusy => (
                "worker_enrollment_busy",
                true,
                "azami worker join --help",
                75,
            ),
            Self::EmptyWorkerInput { next_command } => {
                ("worker_input_empty", true, *next_command, 2)
            }
            Self::WorkerStdinUnreadable { next_command }
            | Self::WorkerInputEncoding { next_command } => {
                client_classification(ClientError::InvalidConfiguration, None, |_| *next_command)
            }
            Self::WorkerInputTooLong { next_command } => {
                client_classification(ClientError::AuthenticationFailed, None, |_| *next_command)
            }
            Self::WorkerPairingTerminalRequired => {
                ("invalid_arguments", false, "azami worker pairing --help", 2)
            }
            Self::OperatorTokenInputCancelled { next_command } => {
                ("worker_input_cancelled", true, *next_command, 130)
            }
            Self::OperatorTokenInputFailed { next_command } => {
                ("worker_input_failed", true, *next_command, 74)
            }
            Self::WorkerPairingInterrupted => (
                "worker_pairing_interrupted",
                false,
                "azami worker pairing --help",
                130,
            ),
            Self::WorkerPairingOutcomeUnknown => client_classification(
                ClientError::OutcomeUnknown,
                None,
                |_| "azami worker pairing --help",
            ),
            Self::WorkerRevocationInterrupted => (
                "worker_revocation_interrupted",
                false,
                "azami worker revoke --help",
                130,
            ),
            Self::WorkerRevocationOutcomeUnknown => client_classification(
                ClientError::OutcomeUnknown,
                None,
                |_| "azami worker revoke --help",
            ),
            Self::InvalidWorkerNodeId => client_classification(
                ClientError::InvalidConfiguration,
                None,
                |_| "azami worker revoke --help",
            ),
            Self::WorkerInputCancelled => (
                "worker_input_cancelled",
                true,
                "azami worker join --help",
                130,
            ),
            Self::WorkerInputFailed => {
                ("worker_input_failed", true, "azami worker join --help", 74)
            }
            Self::SetupLanguageSave { .. } => {
                ("setup_language_save", false, "azami config explain", 78)
            }
            Self::SetupTerminalRequired { next } => {
                ("setup_terminal_required", false, next.as_str(), 2)
            }
            Self::SetupInputClosed { next } => (
                "setup_input_closed",
                false,
                next.as_deref().unwrap_or("azami setup"),
                2,
            ),
            Self::SetupAgentUnavailable => {
                ("setup_agent_unavailable", false, "azami setup --help", 2)
            }
            Self::SetupPluginFailed { next, .. } => {
                ("setup_plugin_failed", false, next.as_str(), 5)
            }
            Self::SetupPluginConfig { .. } => ("setup_plugin_config", false, "azami setup", 5),
            Self::SetupPluginSkillCleanup { next } => {
                ("setup_plugin_skill_cleanup", false, next.as_str(), 5)
            }
            Self::UnknownPlugin { .. } => {
                ("unknown_plugin", false, "azami config plugin --help", 2)
            }
            Self::PluginUnavailable { .. } => {
                ("plugin_unavailable", false, "azami config plugin --help", 5)
            }
            Self::PluginWorkerConfigMismatch { next, .. } => {
                ("plugin_worker_config_mismatch", false, next.as_str(), 5)
            }
            Self::SetupIncomplete { .. } => ("setup_incomplete", false, "azami setup --help", 5),

            Self::Trust(error) => error.classification(),
            Self::OutputFailed(_) => ("output_failed", false, "azami --help", 74),
            Self::MessageRecordedOutput { next, .. } => ("output_failed", false, next.as_str(), 74),
            Self::RecordedOutput { inspect, .. } => ("output_failed", false, inspect.as_str(), 74),
            Self::Client {
                error,
                retry_command,
                inspect_command,
            } => client_classification(*error, retry_command.as_deref(), |action| {
                let inspect = inspect_command
                    .as_deref()
                    .filter(|command| !command.trim().is_empty())
                    .unwrap_or("azami team show --help");
                default_client_guidance(
                    action,
                    inspect,
                    "azami config explain",
                    "azami config explain",
                )
            }),
            Self::MissingOperatorCredential => (
                "client_authentication_failed",
                false,
                "azami config explain",
                12,
            ),
            Self::OperatorCredentialSave { error, resume } => {
                use azami_config::{CredentialError, KeyringError};
                let (code, next, exit) = match error {
                    CredentialError::InvalidToken => {
                        ("operator_token_invalid", "azami operator save --help", 2)
                    }
                    CredentialError::Keyring(KeyringError::MacWrite { .. }) => (
                        "operator_credential_save_unconfirmed",
                        "azami config explain",
                        78,
                    ),
                    CredentialError::Keyring(KeyringError::WriteUnconfirmed) => (
                        "operator_credential_save_unconfirmed",
                        "azami operator --help",
                        78,
                    ),
                    _ => (
                        "operator_credential_save_failed",
                        "azami operator save --help",
                        78,
                    ),
                };
                (code, false, resume.as_deref().unwrap_or(next), exit)
            }
            Self::OperatorCredentialForget(status) => {
                use azami_config::RemovalStatus::Unconfirmed;
                let code = match (status.keyring, status.protected_file) {
                    (Unconfirmed, Unconfirmed) => "operator_credential_forget_unconfirmed",
                    (Unconfirmed, _) => "operator_keyring_removal_unconfirmed",
                    _ => "operator_file_removal_unconfirmed",
                };
                (code, false, "azami operator forget", 78)
            }
            Self::ClientSelfRevocationUnknown { inspect, .. } => (
                "client_self_revocation_unknown",
                false,
                inspect.as_str(),
                ClientError::OutcomeUnknown.exit_code(),
            ),
            Self::OperatorConnection(error) => {
                client_classification(*error, None, |action| match action {
                    RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => {
                        "azami --version"
                    }
                    _ => "azami config explain",
                })
            }
            Self::MemberPreparationTimedOut { .. } => {
                ("client_deadline_exceeded", false, "azami member show", 7)
            }
            Self::MemberConnection(error @ ClientError::MemberBinding(stage)) => (
                error.code(),
                matches!(stage, MemberBindingFailure::ObservationUnavailable(_)),
                member_binding_guidance(*stage).2,
                error.exit_code(),
            ),
            Self::RunWrite {
                error: error @ ClientError::MemberBinding(stage),
                ..
            } => (
                error.code(),
                false,
                member_binding_guidance(*stage).2,
                error.exit_code(),
            ),
            Self::MemberConnection(error) if error.code() == "run_actor_required" => (
                task_code(error.code()),
                false,
                "azami member show",
                error.exit_code(),
            ),
            Self::MemberConnection(error) => {
                client_classification(*error, None, |action| match action {
                    RecoveryAction::RestoreEnrollment => "azami worker join --help",
                    RecoveryAction::RestoreMember
                    | RecoveryAction::RetrySameOperation
                    | RecoveryAction::InspectOutcome
                    | RecoveryAction::InteractWithAgent => "azami worker --help",
                    RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => {
                        "azami --version"
                    }
                    RecoveryAction::InspectConfiguration => "azami config explain",
                })
            }
            Self::ReportRetry {
                error,
                retry_command,
            } => (
                error.code(),
                error.retry_safe(),
                retry_command.as_str(),
                error.exit_code(),
            ),
            Self::ResultSeatBindingChanged {
                error,
                inspect_command,
                ..
            } => (
                error.code(),
                false,
                inspect_command.as_str(),
                error.exit_code(),
            ),
            Self::ReportTooLarge { retry_command, .. } => {
                ("report_body_too_large", false, retry_command.as_str(), 2)
            }
            Self::TeamDirectoryCursor { restart } => {
                ("invalid_team_directory_cursor", false, restart.as_str(), 2)
            }
            Self::RunWrite {
                error,
                subcommand,
                inspect_command,
                ..
            } if error.code() == "delivery_input_lease_active" => (
                error.code(),
                error.retry_safe(),
                inspect_command
                    .as_deref()
                    .unwrap_or_else(|| formation_write_help(subcommand)),
                error.exit_code(),
            ),
            Self::RunWrite {
                error,
                inspect_command: Some(command),
                ..
            } if matches!(
                error,
                ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable
            ) || matches!(
                error.code(),
                "ledger_command_conflict"
                    | "ledger_invalid_event"
                    | "source_formation_mismatch"
                    | "delivery_input_unresolved"
                    | "assignment_already_closed"
                    | "target_member_not_seated"
                    | "target_seat_unavailable"
                    | "target_observation_stale"
                    | "target_selection_changed"
                    | "target_session_ineligible"
                    | "seat_binding_changed"
            ) =>
            {
                client_classification(*error, None, |_| command)
            }
            Self::RunWrite {
                error: error @ ClientError::OutcomeUnknown,
                subcommand: "assign",
                inspect_command: None,
                ..
            } => client_classification(*error, None, |_| "azami task list --all"),
            Self::RunWrite {
                error, subcommand, ..
            } => client_classification(*error, None, |action| {
                run_guidance(*error, action, formation_write_help(subcommand))
            }),
            Self::RunStatus { error, command } => {
                client_classification(*error, Some(command), |action| {
                    run_guidance(*error, action, "azami team show --help")
                })
            }
            Self::RunEnd {
                error,
                inspect_command,
                ..
            } if **error == ClientError::OutcomeUnknown
                || error.code() == "ledger_command_conflict" =>
            {
                client_classification(**error, None, |_| inspect_command)
            }
            Self::RunEnd {
                error,
                retry_command,
                ..
            } => client_classification(**error, Some(retry_command), |action| {
                run_guidance(**error, action, "azami team close --help")
            }),
            Self::CheckFailed { next_command } => ("check_failed", false, next_command.as_str(), 3),
            Self::Timeout { retry_command } => ("timeout", true, retry_command.as_str(), 124),
            Self::ResourceExhausted { retry_command } => {
                ("resource_exhausted", true, retry_command.as_str(), 75)
            }
        };

        let input_lease_deadline = match self {
            Self::RunWrite { error, .. } => error.delivery_input_abandon_after_unix_ms(),
            _ => None,
        };
        let abandon_after_unix_ms = match self {
            Self::RunWrite {
                subcommand: "close",
                ..
            } => None,
            _ => input_lease_deadline,
        };
        let corrections = match self {
            Self::RunEnd {
                unconfirmed_correction_roles,
                ..
            } if !unconfirmed_correction_roles.is_empty() => {
                Some(unconfirmed_correction_roles.as_slice())
            }
            _ => None,
        };
        let next_note = input_lease_deadline
            .and_then(|deadline| input_lease_retry_note(deadline, SystemTime::now(), language));
        let next_note = next_note.or_else(|| {
            let roles = corrections?;
            let title = crate::formation::render_run_message(
                language,
                "herdr-picker-close-correction-unconfirmed",
                &[],
            )?;
            let roles = roles
                .iter()
                .map(|role| role.escape_debug().to_string())
                .collect::<Vec<_>>();
            Some(format!("{title} {}", roles.join(", ")))
        });
        let code = task_code(code);
        let log_code = match self {
            Self::ServerListener { log_code } => *log_code,
            _ => code,
        };
        let observation_stage = match self.member_binding_stage() {
            Some(MemberBindingFailure::ObservationUnavailable(Some(stage))) => Some(stage.as_str()),
            _ => None,
        };
        let mut message = self.message(code, language);
        if let Some(stage) = observation_stage {
            message.push(' ');
            message.push_str(&crate::diagnostics::render(
                language,
                "cli-member-observation-stage",
                &[("stage", MessageValue::Text(stage))],
            ));
        }
        let outcome_command_id = if code == "client_outcome_unknown" {
            match self {
                Self::RunWrite { command_id, .. } => command_id.as_deref(),
                Self::RunEnd { command_id, .. } => Some(command_id.as_ref()),
                Self::Message(failure) => failure.command_id.as_deref(),
                _ => None,
            }
        } else {
            None
        };
        let terminal_message = if let Some(id) = outcome_command_id {
            let id = crate::formation::escape_terminal_text(id, false);
            Some(crate::diagnostics::render(
                language,
                "cli-error-command-outcome-unknown",
                &[("command", MessageValue::Text(&id))],
            ))
        } else if matches!(self, Self::Message(failure) if failure.prepare_timed_out) {
            Some(crate::diagnostics::render(
                language,
                "cli-message-prepare-timed-out-unsent",
                &[],
            ))
        } else {
            None
        };
        FailureReport {
            terminal_message,
            terminal_details: outcome_command_id.is_some() && !matches!(self, Self::Message(_)),
            actor: None,
            observed_progress: None,
            next_cursor: None,
            failed_task_id: None,
            unconfirmed_correction_roles: corrections,
            skipped_unseated_teams: match self {
                Self::Message(error) if !error.skipped_unseated_teams.is_empty() => {
                    Some(&error.skipped_unseated_teams)
                }
                _ => None,
            },
            code,
            log_code,
            message,
            cause: match self {
                Self::LedgerUnavailable { cause, .. } => Some(cause),
                Self::ServerMigrationTimedOut { .. } => Some("startup_deadline_exceeded"),
                Self::ServerMigrationBudgetInsufficient { .. } => {
                    Some("startup_budget_insufficient")
                }
                Self::ReadinessCheckFailed { cause, .. } => *cause,
                Self::LedgerReaderRenewal { stage, .. } => Some(stage),
                _ => None,
            },
            retry_safe,
            retry_same_command: None,
            next_commands: match self {
                Self::Reconnect { next, .. } => next.iter().map(String::as_str).collect(),
                Self::SetupIncomplete { next_commands, .. } => {
                    next_commands.iter().map(String::as_str).collect()
                }
                Self::TaskWaitTimeout {
                    open: Some((_, list)),
                    ..
                } => vec![next_command, list],
                Self::Message(_) if next_command.is_empty() => Vec::new(),
                Self::WorkerEnrollmentInterrupted | Self::WorkerEnrollmentOutcomeUnknown => {
                    vec![next_command, "azami worker recover --help"]
                }
                Self::WorkerReplacementRequired { .. } => {
                    vec![next_command, "azami worker recover --help"]
                }
                Self::ParseArguments(detail) if detail.help != next_command => {
                    vec![detail.help.as_str(), next_command]
                }
                Self::MemberConnection(ClientError::MemberBinding(
                    MemberBindingFailure::ObservationUnavailable(_),
                )) => vec![next_command],
                Self::MemberConnection(ClientError::MemberBinding(_))
                | Self::MemberPreparationTimedOut { .. } => {
                    vec![next_command, "azami worker --help"]
                }
                _ => vec![next_command],
            },
            diagnostic: match self {
                Self::ParseArguments(detail) => Some(detail.detail.clone()),
                Self::MissingOperatorCredential => Some(crate::Diagnostic::credential(
                    crate::DiagnosticReason::MissingLocalCredential,
                )),
                Self::UnseatedRead {
                    missing_pane: true, ..
                } => Some(crate::Diagnostic::credential(
                    crate::DiagnosticReason::MemberPaneContextMissing,
                )),
                Self::PairingOperatorTokenRejected => Some(crate::Diagnostic::credential(
                    crate::DiagnosticReason::RemoteCredentialRejected,
                )),
                Self::WorkerSavedCredentialRejected => Some(crate::Diagnostic::credential(
                    crate::DiagnosticReason::RemoteCredentialRejected,
                )),
                _ if self.remote_credential_rejected() => Some(crate::Diagnostic::credential(
                    crate::DiagnosticReason::RemoteCredentialRejected,
                )),
                _ => self
                    .member_binding_stage()
                    .map(|stage| member_binding_guidance(stage).0)
                    .or_else(|| {
                        (code == "client_member_credential_rejected")
                            .then_some(crate::DiagnosticReason::MemberBindingRejected)
                    })
                    .map(|reason| {
                        let mut diagnostic = crate::Diagnostic::credential(reason);
                        diagnostic.observation_stage = observation_stage;
                        diagnostic
                    }),
            },
            setup: match self {
                Self::SetupIncomplete { setup, .. } => Some(setup),
                _ => None,
            },
            exit_code,
            abandon_after_unix_ms,
            unresolved_delivery_id: match self {
                Self::TaskInputUnresolved { delivery_id, .. } => Some(delivery_id),
                _ => None,
            },
            node_id: match self {
                Self::WorkerEnrollmentCredentialSaveFailed { node_id, .. }
                | Self::WorkerEnrollmentOriginSaveFailed { node_id, .. } => Some(node_id),
                _ => None,
            },
            previous_enrollments: match self {
                Self::WorkerReplacementRequired { previous } => Some(previous),
                _ => None,
            },
            credential_removal: match self {
                Self::OperatorCredentialForget(status) => Some(*status),
                _ => None,
            },
            origin: match self {
                Self::ClientSelfRevocationUnknown { origin, .. } => Some(origin),
                _ => None,
            },
            credential_id: match self {
                Self::ClientSelfRevocationUnknown { credential_id, .. } => Some(credential_id),
                _ => None,
            },
            command_id: match self {
                Self::Reconnect { command, .. } => Some(command),
                _ => None,
            },
            keychain: self.macos_keychain_save(),
            next_note,
            recovery_action: match self {
                Self::ServerMigrationRequired { .. } => Some("run_migration"),
                Self::ServerMigrationTimedOut { .. } => Some("retry_after_contention"),
                Self::ServerMigrationBudgetInsufficient { .. } => Some("retry_startup"),
                Self::ServerMigrationFailed {
                    recovery_action, ..
                } => Some(recovery_action),
                Self::SeatingIdentityPending { .. } => Some("interact_with_agent"),
                Self::RunWrite { error, .. }
                    if error.next_action() == RecoveryAction::InteractWithAgent =>
                {
                    Some("interact_with_agent")
                }
                _ => None,
            },
        }
    }

    fn remote_credential_rejected(&self) -> bool {
        let error = match self {
            Self::Client { error, .. }
            | Self::OperatorConnection(error)
            | Self::MemberConnection(error)
            | Self::Worker { error, .. }
            | Self::InboxRead { error, .. }
            | Self::TaskReportsRead { error, .. }
            | Self::TaskWaitReportsRead { error, .. }
            | Self::ReportRetry { error, .. }
            | Self::RunWrite { error, .. }
            | Self::RunStatus { error, .. } => Some(error),
            Self::RunEnd { error, .. } => Some(error.as_ref()),
            _ => None,
        };
        error == Some(&ClientError::RemoteAuthenticationRejected)
    }

    fn message_key(&self, code: &str) -> String {
        if self.remote_credential_rejected() {
            return "cli-repair-remote-credential".to_owned();
        }
        if let Some(stage) = self.member_binding_stage() {
            return member_binding_guidance(stage).1.to_owned();
        }
        match self {
            Self::TaskWaitTimeout {
                open: Some((has_open, _)),
                ..
            } => match has_open {
                Some(false) => "cli-task-wait-timeout-empty",
                Some(true) => "cli-task-wait-timeout-open",
                None => "cli-task-wait-timeout-unchecked",
            }
            .to_owned(),
            Self::OpenTaskWaitCoordinator => "cli-task-wait-coordinator".to_owned(),
            Self::OpenTaskWaitCursor => "cli-task-wait-invalid-cursor".to_owned(),
            Self::OpenTaskWaitUnsupported => "cli-task-wait-unsupported".to_owned(),
            Self::CodeEnrollment {
                error:
                    CodeEnrollmentError::Refused {
                        reason: CodeEnrollmentRefusal::AuthorityRejected,
                        ..
                    },
                approving: true,
                ..
            } => "cli-error-code-enrollment-approval-authority-rejected".to_owned(),
            #[cfg(windows)]
            Self::Enrollment {
                error: EnrollmentFailure::HttpsRequired,
                ..
            } => "cli-error-enrollment-https-required-windows".to_owned(),
            #[cfg(windows)]
            Self::CodeEnrollment {
                error: CodeEnrollmentError::Unsupported,
                approving: false,
                ..
            } => "cli-error-code-enrollment-unsupported-windows".to_owned(),
            #[cfg(windows)]
            Self::Enrollment {
                error: EnrollmentFailure::WorkerOrigin,
                ..
            } => "cli-error-enrollment-worker-origin-changed-windows".to_owned(),
            Self::MissingOperatorCredential => "cli-repair-local-credential".to_owned(),
            Self::MessageLookupWithWriteInput => "cli-message-lookup-with-write-input".to_owned(),
            Self::InvalidTeamSelector { .. } => "cli-error-invalid-team-selector".to_owned(),
            Self::TeamNameInvalid { .. } => "cli-error-team-name-invalid".to_owned(),
            Self::TeamRenameAuthorityLost { .. } => {
                "cli-error-team-rename-authority-lost".to_owned()
            }
            Self::TaskInputUnresolved { closing: true, .. } => {
                "cli-error-task-close-input-unresolved".to_owned()
            }
            Self::RunWrite {
                subcommand: "close",
                ..
            } if code == "delivery_input_lease_active" => {
                "cli-error-task-close-input-active".to_owned()
            }
            Self::PairingOperatorTokenRejected => "cli-worker-pairing-operator-rejected".to_owned(),
            Self::OperatorTokenInvalid {
                reference: true, ..
            } => "cli-worker-pairing-operator-reference".to_owned(),
            Self::OperatorTokenInvalid {
                reference: false, ..
            } => "cli-worker-pairing-operator-invalid".to_owned(),
            Self::UnseatedRead { operator_read, .. } => operator_read.message_key().to_owned(),
            Self::OperatorTokenInputCancelled { .. } => {
                "cli-operator-token-input-cancelled".to_owned()
            }
            Self::OperatorTokenInputFailed { .. } => "cli-operator-token-input-failed".to_owned(),
            Self::WorkerEnrollmentOutcomeUnknown => {
                "cli-error-worker-enrollment-outcome-unknown".to_owned()
            }
            Self::WorkerPairingOutcomeUnknown => {
                "cli-error-worker-pairing-outcome-unknown".to_owned()
            }
            Self::WorkerRevocationOutcomeUnknown => {
                "cli-error-worker-revocation-outcome-unknown".to_owned()
            }
            Self::InvalidTaskCommandId => "cli-error-invalid-task-command-id".to_owned(),
            Self::FormationFile(_) => "cli-error-formation-file".to_owned(),
            Self::LedgerUnavailable { cause, .. } => {
                format!("cli-error-ledger-connect-{}", cause.replace('_', "-"))
            }
            Self::ServerMigrationBudgetInsufficient { .. } => {
                "cli-error-ledger-migration-budget-insufficient".to_owned()
            }
            Self::ReadinessCheckFailed {
                cause: Some(cause), ..
            } => {
                format!("cli-error-readiness-{}", cause.replace('_', "-"))
            }
            Self::LedgerReaderRegistrationTimedOut { .. } => "cli-error-timeout".to_owned(),
            Self::ReportInput => "cli-error-report-input".to_owned(),
            Self::ReportInputUnreadable => "cli-error-report-input-unreadable".to_owned(),
            Self::ReportInputEncoding => "cli-error-report-input-encoding".to_owned(),
            Self::WorkerStdinUnreadable { .. } => "cli-error-worker-stdin-unreadable".to_owned(),
            Self::WorkerInputEncoding { .. } => "cli-error-worker-input-encoding".to_owned(),
            Self::WorkerInputTooLong { .. } => "cli-error-worker-input-too-long".to_owned(),
            Self::WorkerPairingTerminalRequired => "cli-error-worker-pairing-terminal".to_owned(),
            Self::InvalidWorkerNodeId => "cli-error-worker-node-id".to_owned(),
            Self::MemberAddMixedModes => "cli-error-member-add-mixed-modes".to_owned(),
            Self::MemberAddMissingTarget => "cli-error-member-add-missing-target".to_owned(),
            Self::MissingFormationServerOrigin => {
                "cli-error-missing-formation-server-origin".to_owned()
            }
            Self::OperatorCreateOriginRequired { .. } => {
                "cli-error-operator-create-origin-required".to_owned()
            }
            Self::CodexHookInstallFailedAfterClaude => "cli-error-hook-install-partial".to_owned(),
            Self::CodexHookUninstallFailedAfterClaude => {
                "cli-error-hook-uninstall-partial".to_owned()
            }
            Self::CodexHookInstallConflictAfterClaude
            | Self::CodexHookUninstallConflictAfterClaude => {
                "cli-error-hook-settings-conflict-partial".to_owned()
            }
            Self::InvalidSeatingSelection { .. } => {
                "cli-error-invalid-seating-selection".to_owned()
            }
            Self::RunWrite {
                error: ClientError::RoleAdditionUnsupported,
                ..
            } => "cli-error-client-role-addition-unsupported".to_owned(),
            Self::RunWrite {
                subcommand: "member-rebind",
                ..
            } if matches!(code, "target_session_ineligible" | "seat_binding_changed") => {
                "cli-error-member-rebind-ineligible".to_owned()
            }
            #[cfg(windows)]
            Self::WorkerCredentialStore => "cli-error-worker-credential-store-windows".to_owned(),
            #[cfg(windows)]
            Self::WorkerEnrollmentMissing => {
                "cli-error-worker-enrollment-missing-windows".to_owned()
            }
            #[cfg(windows)]
            Self::WorkerSavedCredentialRejected => {
                "cli-error-worker-saved-credential-rejected-windows".to_owned()
            }
            #[cfg(not(windows))]
            Self::WorkerCredentialStore => "cli-error-worker-credential-store".to_owned(),
            #[cfg(not(windows))]
            Self::WorkerEnrollmentMissing => "cli-error-worker-enrollment-missing".to_owned(),
            #[cfg(not(windows))]
            Self::WorkerSavedCredentialRejected => {
                "cli-error-worker-saved-credential-rejected".to_owned()
            }
            Self::RunEnd { error, .. } if **error == ClientError::OutcomeUnknown => {
                "cli-error-run-end-outcome-unknown".to_owned()
            }
            _ => message_key_for_code(code),
        }
    }

    fn member_binding_stage(&self) -> Option<MemberBindingFailure> {
        match self {
            Self::MemberConnection(ClientError::MemberBinding(stage))
            | Self::ReportRetry {
                error: ClientError::MemberBinding(stage),
                ..
            }
            | Self::RunWrite {
                error: ClientError::MemberBinding(stage),
                ..
            }
            | Self::TaskReportsRead {
                error: ClientError::MemberBinding(stage),
                ..
            }
            | Self::TaskWaitReportsRead {
                error: ClientError::MemberBinding(stage),
                ..
            } => Some(*stage),
            Self::MemberPreparationTimedOut { .. } => {
                Some(MemberBindingFailure::VerificationTimedOut)
            }
            _ => None,
        }
    }

    fn contextual_message(&self) -> Option<(&'static str, Vec<(&'static str, MessageValue<'_>)>)> {
        match self {
            Self::SeatingIdentityPending { seats, .. } => Some((
                "cli-error-selected-seat-identity-pending",
                vec![("seats", MessageValue::Text(seats))],
            )),
            Self::ReadTaskAmbiguous { candidates } => Some((
                "cli-error-task-selection-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::ReadSeatAmbiguous { candidates } => Some((
                "cli-error-member-selection-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::TeamNameAmbiguous { candidates } => Some((
                "cli-error-team-name-ambiguous-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::RunWrite {
                error:
                    ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable,
                subcommand: "rename",
                command_id: Some(id),
                ..
            } => Some((
                "cli-error-team-rename-unknown",
                vec![("command", MessageValue::Text(id))],
            )),
            Self::RunWrite {
                error:
                    ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable,
                subcommand: "member-rebind",
                command_id: Some(id),
                ..
            } => Some((
                "cli-error-member-rebind-unknown",
                vec![("command", MessageValue::Text(id))],
            )),

            Self::RunWrite {
                error: ClientError::OutcomeUnknown,
                subcommand: "assign",
                command_id: Some(id),
                inspect_command,
            } => Some((
                if inspect_command.is_some() {
                    "cli-error-task-create-reconcile"
                } else {
                    "cli-error-task-create-reconcile-unscoped"
                },
                vec![("command", MessageValue::Text(id))],
            )),
            Self::ExplicitTeamSeatUnavailable { inspect } => Some((
                "cli-error-explicit-team-seat-unavailable",
                vec![("command", MessageValue::Text(inspect))],
            )),
            Self::MissingTarget { flag, .. } => Some((
                "cli-error-missing-target",
                vec![("flag", MessageValue::Text(flag))],
            )),
            Self::ConflictingTarget { flag, .. } => Some((
                "cli-error-conflicting-target",
                vec![("flag", MessageValue::Text(flag))],
            )),
            Self::HookOwnershipConflict { path } => Some((
                "cli-error-hook-ownership-conflict",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::Service(ServiceFailure::ExecutableUnavailable { path }) => Some((
                "cli-error-service-executable-unavailable",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::Service(ServiceFailure::AdapterApprovalUnsafe { path }) => Some((
                "cli-error-service-adapter-approval-unsafe",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::Service(ServiceFailure::RecoveryRequired { path }) => Some((
                "cli-error-service-recovery-required",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::Service(ServiceFailure::DirectoryWritable { path }) => Some((
                "cli-error-service-directory-writable",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::Service(ServiceFailure::DirectoryNotPrivate { path }) => Some((
                "cli-error-service-directory-not-private",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::Service(ServiceFailure::ConfigurationAncestorUnsafe { path }) => Some((
                "cli-error-service-configuration-ancestor-unsafe",
                vec![("path", MessageValue::Text(path))],
            )),
            Self::RunWrite {
                error:
                    ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable,
                command_id: Some(id),
                ..
            } => Some((
                "cli-error-run-write-outcome-unknown",
                vec![("command", MessageValue::Text(id))],
            )),
            Self::LedgerReaderRegistrationTimedOut {
                budget_seconds,
                stage,
                ..
            } => Some((
                "cli-error-ledger-reader-registration-timeout",
                vec![
                    ("budget_seconds", MessageValue::Text(budget_seconds)),
                    ("stage", MessageValue::Text(stage)),
                ],
            )),
            Self::WorkerEnrollmentCredentialSaveFailed { node_id, .. } => Some((
                "cli-error-worker-credential-save-failed",
                vec![("node_id", MessageValue::Text(node_id))],
            )),
            Self::WorkerEnrollmentOriginSaveFailed { node_id, .. } => Some((
                "cli-error-worker-enrollment-origin-save-failed",
                vec![("node_id", MessageValue::Text(node_id))],
            )),
            Self::Service(ServiceFailure::ReceiptSocketPathTooLong { path, saved }) => Some((
                if *saved {
                    "cli-error-service-receipt-socket-path-too-long"
                } else {
                    "cli-error-worker-receipt-socket-path-too-long"
                },
                vec![("path", MessageValue::Text(path))],
            )),
            _ => None,
        }
    }

    fn macos_keychain_save(&self) -> Option<azami_config::MacKeychainDiagnostic> {
        match self {
            Self::OperatorCredentialSave {
                error: azami_config::CredentialError::Keyring(error),
                ..
            } => error.macos_diagnostic(),
            _ => None,
        }
    }

    fn message(&self, code: &str, language: Language) -> String {
        if let Self::Reconnect {
            error, no_response, ..
        } = self
        {
            if *no_response
                && let Some(message) = product_message(language, "cli-error-reconnect-no-response")
            {
                return message;
            }
            return product_message(
                language,
                &format!("cli-error-{}", error.code().replace('_', "-")),
            )
            .unwrap_or_else(|| error.to_string());
        }
        if let Self::OperatorCredentialSave { resume, .. } = self
            && let Some(keychain) = self.macos_keychain_save()
        {
            return crate::team_messages::render(
                language,
                "cli-error-macos-keychain-save",
                &[
                    ("stage", MessageValue::Text(keychain.stage.as_str())),
                    (
                        "status",
                        MessageValue::Text(&keychain.os_status.to_string()),
                    ),
                    ("cause", MessageValue::Text(keychain.reason.as_str())),
                    ("registration", MessageValue::Boolean(resume.is_some())),
                ],
            );
        }
        if matches!(self, Self::MessageRecordedOutput { .. }) {
            return crate::team_messages::render(language, "cli-message-recorded-output", &[]);
        }
        if let Self::Message(error) = self {
            return error.message(language);
        }
        if let Self::Service(ServiceFailure::ActivationRetirementRefused { released, .. }) = self {
            let stage_key = if *released {
                "cli-worker-retirement-released"
            } else {
                "cli-worker-retirement-not-paused"
            };
            let stage = product_message(language, stage_key).unwrap_or_default();
            let cause = product_message(language, &message_key_for_code(code)).unwrap_or_default();
            return format!("{stage} {cause}");
        }
        if let Self::ReportTooLarge { bytes, .. } = self {
            let bytes = bytes.to_string();
            return crate::formation::render_run_message(
                language,
                "cli-error-report-body-size",
                &[("bytes", MessageValue::Text(&bytes))],
            ).unwrap_or_else(|| format!("Report is {bytes} bytes. The limit is 64 KiB. Shorten the text before retrying with the same Command ID."));
        }
        if let Self::ResultSeatBindingChanged {
            command_id,
            retry_command,
            ..
        } = self
        {
            let command = crate::formation::escape_terminal_text(command_id, false);
            let retry = crate::formation::escape_terminal_text(retry_command, false);
            return crate::diagnostics::render(
                language,
                "cli-error-result-seat-binding-changed",
                &[
                    ("command", MessageValue::Text(&command)),
                    ("retry", MessageValue::Text(&retry)),
                ],
            );
        }
        if let Self::RecordedOutput {
            summary_key,
            recorded_id,
            command_id,
            ..
        } = self
        {
            let id = crate::formation::escape_terminal_text(recorded_id, false);
            let command = crate::formation::escape_terminal_text(command_id, false);
            let summary = crate::formation::render_run_message(
                language,
                summary_key,
                &[
                    ("id", MessageValue::Text(&id)),
                    ("run", MessageValue::Text(&id)),
                    ("command", MessageValue::Text(&command)),
                ],
            )
            .unwrap_or_else(|| format!("Recorded {id} (command {command})."));
            let guidance =
                product_message(language, "cli-error-recorded-output").unwrap_or_else(|| {
                    "Result output failed. Use the command below to inspect the recorded change."
                        .into()
                });
            return format!("{summary} {guidance}");
        }
        if let Self::WorkerReplacementRequired { previous } = self {
            return crate::worker_pairing::replacement_guidance(language, previous);
        }
        if let Self::InvalidFormation(error) = self {
            return error.to_string();
        }
        if let Self::ParseArguments(detail) = self {
            return detail.message(language);
        }
        if let Self::Skills(error) = self {
            return error.message(language);
        }
        if let Some((key, values)) = self.contextual_message() {
            let render = |language| cached_product_catalog(language)?.render(key, &values).ok();
            if let Some(message) = render(language).or_else(|| render(Language::English)) {
                return message;
            }
        }
        let key = self.message_key(code);
        let message = product_message(language, &key)
            .or_else(|| product_message(Language::English, &key))
            .unwrap_or_else(|| format!("Command failed ({code})."));
        match self {
            Self::SetupLanguageSave { path, source } | Self::SetupPluginConfig { path, source } => {
                match path {
                    Some(path) => format!("{message} {path:?}: {source}"),
                    None => format!("{message} {source}"),
                }
            }
            Self::UnknownPlugin { id } | Self::PluginUnavailable { id } => {
                format!("{message} {id:?}")
            }
            Self::PluginWorkerConfigMismatch {
                current, expected, ..
            } => {
                format!("{message} {expected:?} / {current:?}")
            }
            Self::SetupPluginFailed {
                reason_key, detail, ..
            } => {
                let reason = crate::diagnostics::render(
                    language,
                    reason_key,
                    &[("detail", MessageValue::Text(detail))],
                );
                format!("{message} {reason}")
            }
            Self::InvalidConfiguration { diagnostic } | Self::AgentLaunch { diagnostic } => {
                format!("{message} {diagnostic}")
            }
            Self::ReportRetry { .. } => {
                let key = "cli-error-report-retry-stdin";
                match product_message(language, key)
                    .or_else(|| product_message(Language::English, key))
                {
                    Some(guidance) => format!("{message} {guidance}"),
                    None => message,
                }
            }
            _ => message,
        }
    }
}

fn message_key_for_code(code: &str) -> String {
    format!("cli-error-{}", code.replace('_', "-"))
}

const fn protected_state_classification(help: &str) -> (&str, bool, &str, u8) {
    ("local_protected_state_unsupported", false, help, 69)
}

fn input_lease_retry_note(deadline: i64, now: SystemTime, language: Language) -> Option<String> {
    let deadline = u128::try_from(deadline).ok()?;
    let now = now.duration_since(UNIX_EPOCH).ok()?.as_millis();
    let remaining = deadline.saturating_sub(now).div_ceil(1_000);
    if remaining == 0 {
        return None;
    }
    let seconds = remaining.to_string();
    let values = [("seconds", MessageValue::Text(&seconds))];
    let render = |language| {
        cached_product_catalog(language)?
            .render("cli-next-delivery-input-retry-in", &values)
            .ok()
    };
    render(language).or_else(|| render(Language::English))
}

fn run_guidance(error: ClientError, action: RecoveryAction, help: &'static str) -> &'static str {
    if error.code() == "codex_owned_launch_required" {
        return "azami agent run codex --help";
    }
    match action {
        RecoveryAction::InspectConfiguration
        | RecoveryAction::RestoreEnrollment
        | RecoveryAction::RestoreMember => "azami config explain",
        RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => "azami --version",
        _ => match error.code() {
            "run_actor_required" | "run_not_found" => "azami config explain",
            "ledger_event_kind_unavailable" => "azami server check-ready",
            _ => help,
        },
    }
}

// These registered CLI codes change spelling; transport/storage codes do not.
fn task_code(code: &'static str) -> &'static str {
    match code {
        "assignment_not_found" => "task_not_found",
        "assignment_already_closed" => "task_already_closed",
        "assignment_result_required" => "task_result_required",
        "run_has_open_assignments" => "team_has_open_tasks",
        "run_not_found" => "team_not_found",
        "run_actor_required" => "team_actor_required",
        "run_ended" => "team_ended",
        "member_has_open_assignments" => "member_has_open_tasks",
        _ => code,
    }
}

fn formation_write_help(subcommand: &str) -> &'static str {
    match subcommand {
        "member-add" => "azami member add --help",
        "member-rebind" => "azami member rebind --help",
        "member-restart" => "azami member restart --help",
        "start" => "azami team create --help",
        "rename" => "azami team rename --help",
        "abandon-input" => "azami team abandon-input --help",
        "assign" => "azami task create --help",
        "report" => "azami task write --help",
        "close" => "azami task close --help",
        "cancel" => "azami task cancel --help",
        _ => "azami member add --help",
    }
}

fn member_binding_guidance(
    stage: MemberBindingFailure,
) -> (crate::DiagnosticReason, &'static str, &'static str) {
    use crate::DiagnosticReason as Reason;
    use MemberBindingFailure as Stage;
    match stage {
        Stage::NoPaneContext => (
            Reason::MemberPaneContextMissing,
            "cli-member-no-pane",
            "azami member show",
        ),
        Stage::ObservationMissing => (
            Reason::MemberObservationUnavailable,
            "cli-member-observation-missing",
            "azami worker status",
        ),
        Stage::ObservationUnavailable(_) => (
            Reason::MemberObservationUnavailable,
            "cli-member-observation-unavailable",
            "azami worker status",
        ),
        Stage::BindingChanged => (
            Reason::MemberBindingChanged,
            "cli-member-binding-changed",
            "azami member show",
        ),
        Stage::CallerSessionMismatch => (
            Reason::MemberCallerSessionMismatch,
            "cli-member-caller-session-mismatch",
            "azami member show",
        ),
        Stage::PreparationExpired => (
            Reason::MemberPreparationExpired,
            "cli-member-preparation-expired",
            "azami member show",
        ),
        Stage::PreparationTimedOut => (
            Reason::MemberPreparationTimedOut,
            "cli-member-prepare-rpc-timeout",
            "azami worker status",
        ),
        Stage::ExchangeTimedOut => (
            Reason::MemberExchangeTimedOut,
            "cli-member-exchange-rpc-timeout",
            "azami worker status",
        ),
        Stage::VerificationTimedOut => (
            Reason::MemberVerificationTimedOut,
            "cli-error-member-preparation-timeout",
            "azami member show",
        ),
    }
}

fn client_classification<'a>(
    error: ClientError,
    retry_command: Option<&'a str>,
    guidance: impl FnOnce(RecoveryAction) -> &'a str,
) -> (&'static str, bool, &'a str, u8) {
    let command = match error.code() {
        "ledger_read" | "ledger_history_unreadable" => Some("azami server check-ready"),
        "worker_retirement_pending"
        | "worker_retirement_stale"
        | "worker_retirement_unsupported" => Some("azami worker status"),
        _ => None,
    };
    if let Some(command) = command {
        return (error.code(), error.retry_safe(), command, error.exit_code());
    }
    if matches!(
        error,
        ClientError::LedgerReaderUnavailable | ClientError::LedgerReaderDeadlineExceeded
    ) && retry_command.is_none()
    {
        return (
            error.code(),
            error.retry_safe(),
            "azami server check-ready",
            error.exit_code(),
        );
    }
    let action = error.next_action();
    if action == RecoveryAction::RetrySameOperation
        && let Some(command) = retry_command.filter(|command| !command.trim().is_empty())
    {
        return (error.code(), error.retry_safe(), command, error.exit_code());
    }
    (error.code(), false, guidance(action), error.exit_code())
}

fn default_client_guidance<'a>(
    action: RecoveryAction,
    inspect: &'a str,
    enrollment: &'static str,
    configuration: &'static str,
) -> &'a str {
    match action {
        RecoveryAction::RetrySameOperation
        | RecoveryAction::InspectOutcome
        | RecoveryAction::InteractWithAgent => inspect,
        RecoveryAction::InspectConfiguration => configuration,
        RecoveryAction::RestoreEnrollment => enrollment,
        RecoveryAction::RestoreMember => "azami team show --help",
        RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => "azami --version",
    }
}

impl fmt::Display for FailureReport<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: {}\nretry_safe: {}",
            self.code,
            self.terminal_message.as_deref().unwrap_or(&self.message),
            self.retry_safe
        )?;
        if let Some(actor) = &self.actor {
            write!(
                formatter,
                "\nActor: {}",
                if actor["mode"] == "operator" {
                    "Operator"
                } else {
                    "Member"
                }
            )?;
        }
        if let Some(actor) = &self.actor
            && let (Some(run), Some(member)) =
                (actor["team_id"].as_str(), actor["member_id"].as_str())
        {
            write!(
                formatter,
                "\nSelected Team: {}\nSelected Member: {}\nSelection does not imply write authorization.",
                run.escape_debug(),
                member.escape_debug()
            )?;
        }
        for command in &self.next_commands {
            write!(formatter, "\nnext: {command}")?;
        }
        if let Some(command) = self.retry_same_command {
            write!(formatter, "\nretry: {command}")?;
        }
        if self.terminal_details {
            write!(
                formatter,
                "\n{}",
                crate::formation::escape_terminal_text(&self.message, false)
            )?;
        }
        if let Some(delivery) = self.unresolved_delivery_id {
            write!(formatter, "\nDelivery: {}", delivery.escape_debug())?;
        }
        if let Some(task) = self.failed_task_id {
            write!(formatter, "\nTask: {:?}", task)?;
        }
        if let Some(progress) = self.observed_progress {
            for report in progress {
                write!(
                    formatter,
                    "\nprogress: {:?} / {:?} / {:?}",
                    report.task_id, report.member_id, report.report_id
                )?;
            }
        }
        if let Some(cursor) = self.next_cursor {
            write!(formatter, "\n--after={}", crate::quote_shell_word(cursor))?;
        }
        if let Some(note) = &self.next_note {
            write!(formatter, "\n{note}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod worker_diagnostics {
    use super::*;

    #[test]
    fn worker_protocol_failure_renders_available_guidance_in_both_languages_and_json() {
        let failure = Failure::Worker {
            error: ClientError::ProtocolIncompatible,
            retry_command: None,
        };

        for (language, message) in [
            (
                Language::English,
                "The server and client could not negotiate a compatible protocol. Compare their versions and update through the original installation channel. Upgrade the Homebrew formula, replace the release archive, or rebuild from a compatible source tag.",
            ),
            (
                Language::Japanese,
                "サーバーとクライアントが互換性のあるプロトコルを選べませんでした。両方のバージョンを確認し、元の導入経路で更新してください。Homebrew の formula を更新するか、配布アーカイブを入れ替えるか、互換性のあるソースのタグから再ビルドしてください。",
            ),
        ] {
            assert_eq!(
                failure.terminal_report(language).to_string(),
                format!(
                    "client_protocol_incompatible: {message}\nretry_safe: false\nnext: azami --version"
                ),
            );
        }

        let mut output = Vec::new();
        crate::write_json(&mut output, &failure.report()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(json["code"], "client_protocol_incompatible");
        assert_eq!(json["exit_code"], 13);
        assert_eq!(json["retry_safe"], false);
        assert_eq!(
            json["next_commands"],
            serde_json::json!(["azami --version"])
        );
    }

    #[test]
    fn worker_failures_use_the_shared_client_classification() {
        for (error, code, exit, retry, next) in [
            (
                ClientError::Unavailable,
                "client_unavailable",
                8,
                true,
                "azami worker start",
            ),
            (
                ClientError::ProtocolIncompatible,
                "client_protocol_incompatible",
                13,
                false,
                "azami --version",
            ),
            (
                ClientError::ServerErrorUnknown,
                "client_server_error_unknown",
                14,
                false,
                "azami --version",
            ),
            (
                ClientError::AuthenticationFailed,
                "client_authentication_failed",
                12,
                false,
                "azami worker join --help",
            ),
            (
                ClientError::MemberCredentialRejected,
                "client_member_credential_rejected",
                15,
                false,
                "azami worker --help",
            ),
        ] {
            let failure = Failure::Worker {
                error,
                retry_command: Some("azami worker start"),
            };
            let report = failure.report();
            assert_eq!(report.code, code);
            assert_eq!(report.exit_code, exit);
            assert_eq!(report.retry_safe, retry);
            assert_eq!(report.next_commands, [next]);
        }
    }
}

/// Redacted service lifecycle failures. Manager output and configuration values
/// never become diagnostic text.
#[derive(Clone, Debug, Error)]
pub enum ServiceFailure {
    #[error("a conflicting file was preserved at {path}")]
    RecoveryRequired { path: String },
    #[error("service manager unavailable")]
    ManagerUnavailable,
    #[error("service configuration invalid")]
    ConfigurationInvalid,
    #[error("Worker PATH has no usable absolute entries")]
    WorkerPathEmpty,
    #[error("saved service executable is unavailable at {path}")]
    ExecutableUnavailable { path: String },
    #[error("Worker receipt socket path exceeds the Unix socket limit: {path}")]
    ReceiptSocketPathTooLong { path: String, saved: bool },
    #[error("service definition conflict")]
    DefinitionConflict,
    #[error("other users can write to the service directory {path}")]
    DirectoryWritable { path: String },
    #[error("the service directory {path} is not private")]
    DirectoryNotPrivate { path: String },
    #[error("the service configuration ancestor {path} is unsafe")]
    ConfigurationAncestorUnsafe { path: String },
    #[error("service start failed")]
    StartFailed,
    #[error("service adapter settings require a restart")]
    AdapterRestartRequired,
    #[error("service did not start with the updated adapter settings")]
    AdapterStartFailed,
    #[error("the adapter approval configuration is unsafe at {path}")]
    AdapterApprovalUnsafe { path: String },
    #[error("service stop timed out")]
    StopTimeout,
    #[error("Worker is not ready to retire")]
    ActivationBusy,
    #[error("Worker executable changed during activation")]
    ActivationTargetChanged,
    #[error("Worker activation could not be confirmed")]
    ActivationUncertain,
    #[error("the replacement Worker is waiting for readiness confirmation")]
    ActivationReplacementWaiting,
    #[error("safe retirement is unsupported by the replacement Worker's server")]
    ActivationReplacementUnsupported,
    #[error("Worker retirement was refused")]
    ActivationRetirementRefused {
        reason: WorkerRetirementReason,
        released: bool,
    },
    #[error("service operation failed")]
    OperationFailed,
    #[error("a foreground Worker is already running")]
    ForegroundWorker,
    #[error("the selected terminal adapter is unavailable")]
    ProviderUnavailable,
    #[error("could not verify the current target at the default adapter endpoint")]
    ProviderTargetUnverified,
}

impl ServiceFailure {
    fn code(&self) -> &'static str {
        match self {
            Self::RecoveryRequired { .. } => "service_recovery_required",
            Self::ManagerUnavailable => "service_manager_unavailable",
            Self::ConfigurationInvalid => "service_configuration_invalid",
            Self::WorkerPathEmpty => "service_worker_path_empty",
            Self::DefinitionConflict => "service_definition_conflict",
            Self::ReceiptSocketPathTooLong { .. } => "worker_receipt_socket_path_too_long",
            Self::DirectoryWritable { .. } => "service_directory_writable",
            Self::DirectoryNotPrivate { .. } => "service_directory_not_private",
            Self::ConfigurationAncestorUnsafe { .. } => "service_configuration_ancestor_unsafe",
            Self::ExecutableUnavailable { .. } => "service_executable_unavailable",
            Self::StartFailed => "service_start_failed",
            Self::AdapterRestartRequired => "service_adapter_restart_required",
            Self::AdapterStartFailed => "service_adapter_start_failed",
            Self::AdapterApprovalUnsafe { .. } => "service_adapter_approval_unsafe",
            Self::StopTimeout => "service_stop_timeout",
            Self::ActivationBusy => "service_activation_busy",
            Self::ActivationTargetChanged => "service_activation_target_changed",
            Self::ActivationUncertain => "service_activation_uncertain",
            Self::ActivationReplacementWaiting => "service_activation_replacement_waiting",
            Self::ActivationReplacementUnsupported => "service_activation_replacement_unsupported",
            Self::ActivationRetirementRefused { reason, .. } => match reason {
                WorkerRetirementReason::Unsupported => "worker_retirement_unsupported",
                WorkerRetirementReason::Stale => "worker_retirement_stale",
                WorkerRetirementReason::PendingEvidence => "worker_retirement_pending",
            },
            Self::OperationFailed => "service_operation_failed",
            Self::ForegroundWorker => "service_foreground_worker",
            Self::ProviderUnavailable => "service_provider_unavailable",
            Self::ProviderTargetUnverified => "service_provider_pane_unverified",
        }
    }
}

/// Allowlisted retirement refusals that can cross the managed Worker boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerRetirementReason {
    Unsupported,
    Stale,
    PendingEvidence,
}

impl From<azami_client::WorkerRetirementRefusal> for WorkerRetirementReason {
    fn from(reason: azami_client::WorkerRetirementRefusal) -> Self {
        use azami_client::WorkerRetirementRefusal;
        match reason {
            WorkerRetirementRefusal::Unsupported => Self::Unsupported,
            WorkerRetirementRefusal::Stale => Self::Stale,
            WorkerRetirementRefusal::PendingEvidence => Self::PendingEvidence,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EnrollmentFailure {
    #[error("Registration requires a terminal.")]
    Terminal,
    #[error("The effective server origin is different.")]
    Origin,
    #[error("Code registration requires HTTPS.")]
    HttpsRequired,
    #[error("An explicit Operator credential overrides registration.")]
    Override,
    #[error("The registration could not be saved or selected.")]
    Store,
    #[error("Could not confirm the Worker credential in Credential Manager.")]
    WorkerCredentialSave,
    #[error("The local credential slot is busy.")]
    Busy,
    #[error("The pending registration requests different scopes.")]
    PendingScope,
    #[error("An existing Worker registration requires explicit replacement.")]
    Replacement,
    #[error("The selected Worker registration belongs to another Server.")]
    WorkerOrigin,
    #[error("The current Worker registration could not be verified.")]
    WorkerIdentity,
    #[error("Registration did not activate.")]
    Inactive,
    #[error("The approval code expired. Run the registration command again.")]
    CodeExpired,
    #[error("The approval was not confirmed.")]
    ApprovalPending,
}

impl EnrollmentFailure {
    fn classify(&self) -> (&'static str, bool, u8) {
        match self {
            Self::Terminal => ("enrollment_terminal_required", false, 2),
            Self::Origin => ("enrollment_origin_mismatch", false, 2),
            Self::HttpsRequired => ("enrollment_https_required", false, 2),
            Self::Override => ("enrollment_credential_override", false, 2),
            Self::Store => ("enrollment_store_unconfirmed", true, 5),
            Self::WorkerCredentialSave => {
                ("enrollment_worker_credential_save_unconfirmed", true, 5)
            }
            Self::Busy => ("enrollment_slot_busy", true, 5),
            Self::PendingScope => ("enrollment_pending_scope", false, 5),
            Self::Replacement => ("enrollment_worker_replacement_required", false, 5),
            Self::WorkerOrigin => ("enrollment_worker_origin_changed", false, 5),
            Self::WorkerIdentity => ("enrollment_worker_identity_unconfirmed", false, 5),
            Self::Inactive => ("enrollment_inactive", false, 5),
            Self::CodeExpired => ("enrollment_code_expired", false, 5),
            Self::ApprovalPending => ("enrollment_approval_pending", true, 5),
        }
    }
}
