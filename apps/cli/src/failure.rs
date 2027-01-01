mod classification;
mod presentation;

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

/// Help for a read that needs a verified window.
#[derive(Clone, Copy, Debug)]
pub enum WindowRead {
    TeamList,
    PaneList,
    TeamShow,
    MemberList,
    MemberShow,
}

impl WindowRead {
    const fn next_command(self) -> &'static str {
        match self {
            Self::TeamList => "azami team list --help",
            Self::PaneList => "azami pane list --help",
            Self::TeamShow => "azami team show --help",
            Self::MemberList => "azami member list --help",
            Self::MemberShow => "azami member show --help",
        }
    }
}

/// Failures while exporting or resolving provisioned TLS trust.
#[derive(Debug, Error)]
pub enum CoordinatorRecoveryFailure {
    #[error("No verified replacement is available for the coordinator in this window.")]
    Ineligible,
    #[error("The reviewed placement or observation changed. Review the current coordinator again.")]
    Changed,
    #[error("The coordinator recovery could not be confirmed.")]
    Unknown,
}

/// The Server port that is taken, and whether another Server holds it.
#[derive(Clone, Copy, Debug)]
pub enum ServerListenerKind {
    Api,
    Health,
    AnotherServer,
}

/// Failure categories shared by CLI commands.
#[derive(Debug, Error)]
#[error("{}", self.report().message)]
pub enum Failure {
    CoordinatorRecovery {
        error: CoordinatorRecoveryFailure,
        next: String,
        command_id: Option<String>,
    },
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
    TeamCreateSeatsWithoutFormation,
    TeamCreateWindowSeated {
        seats: String,
        next: String,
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
    #[error("Task creation accepts its details in --summary.")]
    TaskCreateInput,

    #[error("No active Member seat matches the specified Team.")]
    ExplicitTeamSeatUnavailable {
        inspect: String,
    },
    #[error("No seated Member matches that Member or Role ID in this Team.")]
    RebindMemberNotFound {
        inspect: String,
    },
    MemberSelection(#[from] crate::member_selection::SelectionError),
    #[error("This terminal has no verified Member seat for the read.")]
    UnseatedRead {
        missing_pane: bool,
        window_read: WindowRead,
    },
    PendingPaneList(Box<Failure>),
    SelectedMember {
        run: String,
        member: String,
        error: Box<Failure>,
    },
    CoordinatorRecoveryNeedsMove(Box<Failure>),
    SelectedActor(Box<Failure>),
    Service(ServiceFailure),
    TaskWaitTimeout {
        command: String,
        open: Option<Option<bool>>,
        task_list: String,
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
    MemberAddNoEligibleWindow,
    MemberAddAmbiguousRole {
        candidates: String,
    },
    MemberAddAmbiguousWindow {
        candidates: String,
    },
    TaskSelection(crate::task_selection::SelectionError),
    NoTaskReadyToClose,
    TaskCloseTargetIdRequired {
        inspect: String,
    },
    TaskCloseAmbiguous {
        candidates: String,
    },
    ReadTaskAmbiguous {
        candidates: String,
    },
    ReadSeatAmbiguous {
        candidates: String,
    },
    PositionalTeamAmbiguous {
        candidates: String,
        help: &'static str,
    },
    TaskFullIdRequired {
        next: String,
    },
    InvalidArguments,
    ManagedCodexProfile,
    ParseArguments(Box<crate::ParseDiagnostic>),
    InvalidTaskCommandId,
    TaskIdPrefixRequired {
        help: String,
    },
    FormationFile(#[source] std::io::Error),
    InvalidFormation(#[source] azami_formation::FormationParseError),
    ReportTaskRequired,
    MemberDisplayTargetNotFound {
        inspect: String,
    },
    ReportInput,
    ReportInputUnreadable,
    ReportInputEncoding,
    InvalidTaskListCursor {
        restart: String,
    },
    InvalidTaskReportPageToken {
        restart: String,
    },
    SeatingWindowOccupied {
        member: String,
        move_command: String,
        delete_command: String,
    },
    TaskInputUnresolved {
        delivery_id: String,
        inspect_command: String,
        closing: bool,
        member_has_open_tasks: bool,
        abandon_after_unix_ms: Option<i64>,
    },
    TaskReportsRead {
        error: ClientError,
        command: String,
    },
    InvalidSeatingSelection {
        subcommand: &'static str,
    },
    SeatedMemberNotFound {
        target: String,
        inspect: String,
    },
    SeatingObservationStale {
        subcommand: &'static str,
    },
    SeatingSharedServerDisconnected,
    SeatingIdentityPending {
        subcommand: &'static str,
        seats: String,
    },
    MissingFormationServerOrigin,
    InvalidConfiguration {
        diagnostic: String,
    },
    ServerConfiguration {
        diagnostic: String,
        check_command: String,
    },
    /// A Server configuration file is missing, unreadable, or has an invalid setting.
    ServerConfigurationFile {
        error: azami_config::ConfigError,
        check_command: String,
    },
    ServerFailed,
    ServerEnrollmentAdminBusy {
        show_command: String,
    },
    /// The enrollment settings do not fit the registry in the Ledger.
    ServerEnrollmentRefused {
        cause: &'static str,
        start_command: String,
    },
    /// Another program already listens on a port that the Server needs.
    ServerPortInUse {
        listener: ServerListenerKind,
        port: u16,
        next_command: String,
    },
    LedgerUnavailable {
        cause: &'static str,
        retry_safe: bool,
        retry_command: Option<String>,
    },
    /// A Server port setting is not a usable port number.
    ServerPortInvalid {
        setting: &'static str,
        check_command: String,
    },
    /// The API and health checks are configured with the same port.
    ServerPortConflict {
        port: u16,
        check_command: String,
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
    /// A newer Server activated records that this version cannot read.
    LedgerReaderIncompatible,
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
    ServerRestartUnavailable {
        check_command: String,
    },
    ReadinessStarting {
        retry_command: String,
    },
    Worker {
        error: ClientError,
        retry_command: Option<&'static str>,
    },
    WorkerInputCancelled,
    WorkerInputFailed,
    WorkerEnrollmentBusy,
    WorkerCredentialStore,
    WorkerEnrollmentMissing,
    WorkerSavedCredentialRejected,
    HookInstallFailed,
    HookInstallUnsupported,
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
    #[error("Could not confirm that the Worker stopped before uninstalling the plugin.")]
    PluginWorkerStopUnconfirmed {
        next: String,
        #[source]
        source: ServiceFailure,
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
    OperatorConnection(ClientError),
    MemberConnection(ClientError),
    MemberPreparationTimedOut {
        deadline: std::time::Instant,
    },
    ReportRetry {
        error: ClientError,
        retry_command: String,
    },
    ReportTooLarge {
        bytes: Option<usize>,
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
    RunEnd {
        error: Box<ClientError>,
        command_id: String,
        inspect_command: String,
        retry_command: String,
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
    /// Seconds remaining before the proposed input recovery may be attempted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
    /// Delivery blocking a Task closure or cancellation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved_delivery_id: Option<&'a str>,
    /// Node confirmed enrolled by the server before a local save failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_id: Option<&'a str>,
    #[serde(skip)]
    terminal_message: Option<String>,
    #[serde(skip)]
    terminal_details: bool,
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
                crate::quote_command_word(team)
            )
        };
        Self::TaskFullIdRequired { next }
    }

    pub fn task_wait_timeout(command: String) -> Self {
        Self::TaskWaitTimeout {
            command,
            open: None,
            task_list: "azami task list".into(),
        }
    }

    pub fn with_task_wait_list(mut self, list: String) -> Self {
        let mut failure = &mut self;
        while let Self::SelectedMember { error, .. } | Self::TaskWaitContext { error, .. } = failure
        {
            failure = error;
        }
        if let Self::TaskWaitTimeout {
            open: None,
            task_list,
            ..
        } = failure
        {
            *task_list = list;
        }
        self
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

    /// Preserve the selected Member in inspection and exact-retry guidance.
    pub fn for_member(mut self, actor: &crate::MemberArgs) -> Self {
        let inspect = format!("azami team show {}", crate::quote_command_word(&actor.run));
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
                        crate::quote_command_word(&actor.run)
                    );
                }
            }
            Self::RunEnd {
                inspect_command, ..
            } => {
                *inspect_command = inspect;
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

    /// Explain how to recover a verified seat for a read.
    #[must_use]
    pub fn for_window_read(self, window_read: WindowRead) -> Self {
        let missing_pane = match self {
            Self::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::ObservationUnavailable(_),
            )) if matches!(window_read, WindowRead::PaneList) => {
                return Self::PendingPaneList(Box::new(self));
            }
            Self::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::NoPaneContext,
            )) => true,
            Self::MemberSelection(crate::member_selection::SelectionError::NoMatch) => false,
            other => return other,
        };
        Self::UnseatedRead {
            missing_pane,
            window_read,
        }
    }

    /// Localize terminal prose without changing the machine-readable classification.
    pub fn terminal_report(&self, language: Language) -> FailureReport<'_> {
        if let Some(report) = self.contextual_terminal_report(language) {
            return report;
        }
        let (code, retry_safe, next_command, exit_code) = self.classification();

        let input_lease_deadline = match self {
            Self::RunWrite { error, .. } => error.delivery_input_abandon_after_unix_ms(),
            Self::TaskInputUnresolved {
                abandon_after_unix_ms,
                ..
            } => *abandon_after_unix_ms,
            _ => None,
        };
        let abandon_after_unix_ms = match self {
            Self::RunWrite {
                subcommand: "close",
                ..
            } => None,
            _ => input_lease_deadline,
        };
        let retry_after_seconds = input_lease_deadline
            .and_then(|deadline| input_lease_remaining_seconds(deadline, SystemTime::now()));
        let code = task_code(code);
        let observation_stage = match self.member_binding_stage() {
            Some(MemberBindingFailure::ObservationUnavailable(Some(stage))) => Some(stage.as_str()),
            _ => None,
        };
        let handshake = self.handshake_message(language);
        let version_check = handshake.is_some();
        let mut message = handshake.unwrap_or_else(|| self.message(code, language));
        if let Self::Enrollment {
            error:
                EnrollmentFailure::ConfiguredOrigin { sources }
                | EnrollmentFailure::WorkerOriginSwitch {
                    sources: Some(sources),
                },
            ..
        } = self
        {
            let sources = crate::formation::escape_terminal_text(sources, false);
            message.push(' ');
            message.push_str(&crate::diagnostics::render(
                language,
                "cli-error-enrollment-origin-settings",
                &[("sources", MessageValue::Text(&sources))],
            ));
        }
        if let Some(seconds) = retry_after_seconds {
            let blocked = matches!(self, Self::TaskInputUnresolved { closing: false, .. });
            let key = match (blocked, seconds) {
                (true, 0) => "cli-next-delivery-input-abandon-now",
                (true, _) => "cli-next-delivery-input-abandon-in",
                (false, 0) => "cli-next-delivery-input-retry-now",
                (false, _) => "cli-next-delivery-input-retry-in",
            };
            message.push(' ');
            message.push_str(&crate::diagnostics::render(
                language,
                key,
                &[("seconds", MessageValue::Text(&seconds.to_string()))],
            ));
        }
        if let Some(stage) = observation_stage {
            message.push(' ');
            message.push_str(&crate::diagnostics::render(
                language,
                "cli-member-observation-stage",
                &[("stage", MessageValue::Text(stage))],
            ));
        }
        let observation_stage = match self.member_binding_stage() {
            Some(MemberBindingFailure::VerificationTimedOut(Some(stage))) => Some(stage.as_str()),
            _ => observation_stage,
        };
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
        } else if let Self::UnseatedRead {
            missing_pane: false,
            window_read: WindowRead::MemberShow,
        } = self
        {
            Some(crate::diagnostics::render(
                language,
                "cli-member-show-unseated",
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
            code,
            message,
            cause: match self {
                Self::LedgerUnavailable { cause, .. }
                | Self::ServerEnrollmentRefused { cause, .. } => Some(cause),
                Self::ServerMigrationTimedOut { .. } => Some("startup_deadline_exceeded"),
                Self::ServerMigrationBudgetInsufficient { .. } => {
                    Some("startup_budget_insufficient")
                }
                Self::ReadinessCheckFailed { cause, .. } => *cause,
                Self::LedgerReaderRenewal { stage, .. } => Some(stage),
                _ => None,
            },
            retry_safe,
            retry_same_command: match self {
                Self::RunEnd {
                    error,
                    retry_command,
                    ..
                } if **error == ClientError::OutcomeUnknown => Some(retry_command),
                _ => None,
            },
            next_commands: match self {
                _ if version_check => vec!["azami --version"],
                Self::Enrollment {
                    error: EnrollmentFailure::WorkerOriginSwitch { .. },
                    ..
                } => vec!["azami node delete", next_command],
                Self::RunWrite {
                    error: ClientError::OutcomeUnknown,
                    subcommand: "start",
                    ..
                } => vec![next_command, "azami team list"],
                Self::Reconnect { next, .. } => next.iter().map(String::as_str).collect(),
                Self::SeatingWindowOccupied {
                    move_command,
                    delete_command,
                    ..
                } => vec![move_command, delete_command],
                Self::SetupIncomplete { next_commands, .. } => {
                    next_commands.iter().map(String::as_str).collect()
                }
                Self::TaskWaitTimeout { task_list, .. } => vec![next_command, task_list],
                Self::ManagedCodexProfile => Vec::new(),
                Self::Message(_) | Self::Skills(_) if next_command.is_empty() => Vec::new(),
                Self::WorkerSavedCredentialRejected => {
                    vec![next_command, "azami node delete --help"]
                }
                Self::ParseArguments(detail) if detail.help != next_command => {
                    vec![detail.help.as_str(), next_command]
                }
                Self::MemberConnection(ClientError::MemberBinding(
                    MemberBindingFailure::NoPaneContext
                    | MemberBindingFailure::ObservationUnavailable(_),
                )) => vec![next_command],
                Self::MemberConnection(ClientError::MemberBinding(_))
                | Self::MemberPreparationTimedOut { .. } => {
                    vec![next_command, "azami worker --help"]
                }
                _ => vec![next_command],
            },
            diagnostic: match self {
                Self::ParseArguments(detail) => Some(detail.detail.clone()),
                Self::UnseatedRead {
                    missing_pane: true, ..
                } => Some(crate::Diagnostic::credential(
                    crate::DiagnosticReason::MemberPaneContextMissing,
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
            retry_after_seconds,
            unresolved_delivery_id: match self {
                Self::TaskInputUnresolved { delivery_id, .. } => Some(delivery_id),
                _ => None,
            },
            origin: None,
            credential_id: None,
            command_id: match self {
                Self::Reconnect { command, .. } => Some(command),
                Self::CoordinatorRecovery { command_id, .. } => command_id.as_deref(),
                Self::RunWrite {
                    subcommand: "start",
                    ..
                } => outcome_command_id,
                _ => None,
            },
            recovery_action: match self {
                Self::ServerMigrationRequired { .. } => Some("run_migration"),
                Self::ServerMigrationTimedOut { .. } => Some("retry_after_contention"),
                Self::ServerMigrationBudgetInsufficient { .. } => Some("retry_startup"),
                Self::ServerMigrationFailed {
                    recovery_action, ..
                } => Some(recovery_action),
                Self::LedgerReaderIncompatible => Some("use_compatible_release"),
                Self::RunWrite { error, .. }
                    if error.next_action() == RecoveryAction::InteractWithAgent =>
                {
                    Some("interact_with_agent")
                }
                _ => None,
            },
        }
    }

    fn client_error(&self) -> Option<&ClientError> {
        match self {
            Self::OperatorConnection(error)
            | Self::MemberConnection(error)
            | Self::Worker { error, .. }
            | Self::TaskReportsRead { error, .. }
            | Self::TaskWaitReportsRead { error, .. }
            | Self::ReportRetry { error, .. }
            | Self::RunWrite { error, .. } => Some(error),
            Self::RunEnd { error, .. } => Some(error.as_ref()),
            _ => None,
        }
    }

    fn remote_credential_rejected(&self) -> bool {
        self.client_error() == Some(&ClientError::RemoteAuthenticationRejected)
    }

    fn handshake_message(&self, language: Language) -> Option<String> {
        use azami_client::team_messages::MessageCallError;
        let error = match self {
            Self::CodeEnrollment {
                error: CodeEnrollmentError::Connection(error),
                ..
            } => error,
            Self::Message(failure) if let MessageCallError::Connection(error) = &failure.error => {
                error
            }
            _ => self.client_error()?,
        };
        let ClientError::HandshakeMismatch {
            local: (low, high),
            peer,
            missing,
        } = *error
        else {
            return None;
        };
        let caller = match self {
            Self::Worker { .. } => "Worker",
            _ => "CLI",
        };
        let (key, detail) = match (peer, missing) {
            (_, Some(capability)) => ("cli-handshake-missing", capability.as_str()),
            (Some((min, max)), None) if (1..=max).contains(&min) && max < low => {
                ("cli-handshake-older", "Server")
            }
            (Some((min, max)), None) if min <= max && min > high => ("cli-handshake-older", caller),
            _ => ("cli-handshake-unknown", ""),
        };
        let versions = |(min, max): (u32, u32)| {
            if min == max {
                min.to_string()
            } else {
                format!("{min}–{max}")
            }
        };
        let peer = peer.map(versions);
        Some(crate::diagnostics::render(
            language,
            key,
            &[
                ("detail", MessageValue::Text(detail)),
                ("local", MessageValue::Text(&versions((low, high)))),
                ("peer", MessageValue::Text(peer.as_deref().unwrap_or("—"))),
            ],
        ))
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
                open: Some(has_open),
                ..
            } => match has_open {
                Some(false) => "cli-task-wait-timeout-empty",
                Some(true) => "cli-task-wait-timeout-open",
                None => "cli-task-wait-timeout-unchecked",
            }
            .to_owned(),
            Self::ManagedCodexProfile => "cli-error-managed-codex-profile".to_owned(),
            Self::OpenTaskWaitCoordinator => "cli-task-wait-coordinator".to_owned(),
            Self::OpenTaskWaitCursor => "cli-task-wait-invalid-cursor".to_owned(),
            Self::OpenTaskWaitUnsupported => "cli-task-wait-unsupported".to_owned(),
            Self::TaskReportsRead { error, .. } if error.explicitly_requires_team_actor() => {
                "cli-error-task-read-actor-required".to_owned()
            }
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
            Self::Enrollment {
                error: EnrollmentFailure::WorkerOriginSwitch { .. },
                ..
            } => "cli-error-enrollment-worker-origin-change-refused".to_owned(),
            #[cfg(windows)]
            Self::Enrollment {
                error: EnrollmentFailure::WorkerOrigin,
                ..
            } => "cli-error-enrollment-worker-origin-changed-windows".to_owned(),
            Self::MessageLookupWithWriteInput => "cli-message-lookup-with-write-input".to_owned(),
            Self::InvalidTeamSelector { .. } => "cli-error-invalid-team-selector".to_owned(),
            Self::TeamCreateSeatsWithoutFormation => {
                "cli-error-team-create-seats-without-formation".to_owned()
            }
            Self::TeamNameInvalid { .. } => "cli-error-team-name-invalid".to_owned(),
            Self::TeamRenameAuthorityLost { .. } => {
                "cli-error-team-rename-authority-lost".to_owned()
            }
            Self::TaskInputUnresolved {
                member_has_open_tasks: true,
                ..
            } => "cli-error-member-delete-open-tasks-and-input".to_owned(),
            Self::TaskInputUnresolved { closing: false, .. } => {
                "cli-error-input-blocks-mutation".to_owned()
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
            Self::UnseatedRead { .. } => "cli-read-unseated-window".into(),
            Self::InvalidTaskCommandId => "cli-error-invalid-task-command-id".to_owned(),
            Self::ReportTaskRequired => "cli-error-report-task-required".to_owned(),
            Self::MemberDisplayTargetNotFound { .. } => {
                "cli-error-member-display-target-not-found".to_owned()
            }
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
            Self::MemberAddMixedModes => "cli-error-member-add-mixed-modes".to_owned(),
            Self::MemberAddMissingTarget => "cli-error-member-add-missing-target".to_owned(),
            Self::MemberAddNoEligibleWindow => "cli-error-member-add-no-window".to_owned(),
            Self::MissingFormationServerOrigin => {
                "cli-error-missing-formation-server-origin".to_owned()
            }
            Self::CodexHookInstallFailedAfterClaude => "cli-error-hook-install-partial".to_owned(),
            Self::CodexHookUninstallFailedAfterClaude => {
                "cli-error-hook-uninstall-partial".to_owned()
            }
            Self::CodexHookInstallConflictAfterClaude
            | Self::CodexHookUninstallConflictAfterClaude => {
                "cli-error-hook-settings-conflict-partial".to_owned()
            }
            Self::InvalidSeatingSelection {
                subcommand: "start",
            } => "cli-error-invalid-initial-seating-selection".to_owned(),
            Self::InvalidSeatingSelection { .. } => {
                "cli-error-invalid-seating-selection".to_owned()
            }
            Self::SeatingSharedServerDisconnected => {
                "cli-pane-shared-server-disconnected".to_owned()
            }
            Self::SeatedMemberNotFound { .. } => "cli-error-seated-member-not-found".to_owned(),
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
            #[cfg(not(windows))]
            Self::WorkerCredentialStore => "cli-error-worker-credential-store".to_owned(),
            #[cfg(not(windows))]
            Self::WorkerEnrollmentMissing => "cli-error-worker-enrollment-missing".to_owned(),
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
                Some(MemberBindingFailure::VerificationTimedOut(None))
            }
            _ => None,
        }
    }

    fn contextual_message(&self) -> Option<(&'static str, Vec<(&'static str, MessageValue<'_>)>)> {
        match self {
            Self::TeamCreateWindowSeated { seats, .. } => Some((
                "cli-error-team-create-window-seated",
                vec![("seats", MessageValue::Text(seats))],
            )),
            Self::SeatingIdentityPending { seats, .. } => Some((
                "cli-error-selected-seat-identity-pending",
                vec![("seats", MessageValue::Text(seats))],
            )),
            Self::MemberAddAmbiguousRole { candidates } => Some((
                "cli-error-member-add-role-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::MemberAddAmbiguousWindow { candidates } => Some((
                "cli-error-member-add-window-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::NoTaskReadyToClose => Some(("cli-error-no-task-ready-to-close", vec![])),
            Self::TaskCloseAmbiguous { candidates } => Some((
                "cli-error-task-close-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::ReadTaskAmbiguous { candidates } => Some((
                "cli-error-task-selection-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::ReadSeatAmbiguous { candidates } => Some((
                "cli-error-member-selection-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::PositionalTeamAmbiguous { candidates, .. } => Some((
                "cli-error-positional-team-selection-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::SeatedMemberNotFound { target, .. } => Some((
                "cli-error-seated-member-not-found",
                vec![("target", MessageValue::Text(target))],
            )),
            Self::TeamNameAmbiguous { candidates } => Some((
                "cli-error-team-name-ambiguous-candidates",
                vec![("candidates", MessageValue::Text(candidates))],
            )),
            Self::RunWrite {
                error: ClientError::OutcomeUnknown,
                subcommand: "member-add" | "start",
                command_id: Some(id),
                ..
            } => Some((
                "cli-error-seat-write-outcome-unknown",
                vec![("command", MessageValue::Text(id))],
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
                ..
            } => Some((
                "cli-error-task-create-reconcile",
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
        if let Self::SeatingWindowOccupied { member, .. } = self {
            let member = crate::formation::escape_terminal_text(member, false);
            return crate::diagnostics::render(
                language,
                "cli-error-seating-window-occupied-member",
                &[("member", MessageValue::Text(&member))],
            );
        }
        if let Self::ReportTooLarge { bytes, .. } = self {
            let Some(bytes) = bytes else {
                return product_message(language, "cli-error-report-input-over-limit")
                    .unwrap_or_else(|| "The Report exceeds 64 KiB. Shorten the text before submitting and reuse the Command ID if supplied.".into());
            };
            let bytes = bytes.to_string();
            return crate::formation::render_run_message(
                language,
                "cli-error-report-body-size",
                &[("bytes", MessageValue::Text(&bytes))],
            ).unwrap_or_else(|| format!("Report is {bytes} bytes. The limit is 64 KiB. Shorten the text before retrying with the same Command ID."));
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
        if let Self::InvalidFormation(error) = self {
            return error.to_string();
        }
        if let Self::ParseArguments(detail) = self {
            return detail.message(language);
        }
        if let Self::Skills(error) = self {
            return error.message(language);
        }
        if let Self::ServerPortInvalid { setting, .. } = self {
            return crate::diagnostics::render(
                language,
                "cli-error-invalid-port",
                &[("setting", MessageValue::Text(setting))],
            );
        }
        if let Self::ServerPortConflict { port, .. } = self {
            return crate::diagnostics::render(
                language,
                "cli-error-port-conflict",
                &[("port", MessageValue::Text(&port.to_string()))],
            );
        }
        if let Self::ServerPortInUse { listener, port, .. } = self {
            return server_port_message(*listener, *port, language);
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
            Self::ServerEnrollmentRefused { cause, .. } => {
                let key = message_key_for_code(cause);
                format!(
                    "{message} {}",
                    crate::diagnostics::render(language, &key, &[])
                )
            }
            Self::ServerConfigurationFile { error, .. } => {
                format!("{message} {}", server_file_message(error, language))
            }
            Self::InvalidConfiguration { diagnostic }
            | Self::ServerConfiguration { diagnostic, .. }
            | Self::AgentLaunch { diagnostic } => {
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

fn server_port_message(listener: ServerListenerKind, port: u16, language: Language) -> String {
    let port = port.to_string();
    let render =
        |key| crate::diagnostics::render(language, key, &[("port", MessageValue::Text(&port))]);
    match listener {
        ServerListenerKind::Api => render("cli-error-server-api-port-in-use"),
        ServerListenerKind::Health => render("cli-error-server-health-port-in-use"),
        ServerListenerKind::AnotherServer => format!(
            "{} {}",
            render("cli-error-server-enrollment-admin-busy"),
            render("cli-server-running-health-port"),
        ),
    }
}

/// Point to the file, line, and setting to correct without repeating its value.
fn server_file_message(error: &azami_config::ConfigError, language: Language) -> String {
    use azami_config::{ConfigError, InvalidConfig};

    let (key, path, location) = match error {
        ConfigError::Read { path, kind } if *kind == std::io::ErrorKind::NotFound => {
            ("cli-server-config-file-missing", path, None)
        }
        ConfigError::Read { path, .. } => ("cli-server-config-file-unreadable", path, None),
        ConfigError::Invalid {
            path,
            kind: InvalidConfig::Schema,
            line,
            setting,
            ..
        } => match setting {
            Some(setting) => (
                "cli-server-config-file-setting",
                path,
                Some((line, setting.as_str())),
            ),
            None => ("cli-server-config-file-syntax", path, Some((line, ""))),
        },
        ConfigError::Invalid { path, .. } => ("cli-server-config-file-version", path, None),
        ConfigError::DuplicateRepositoryFiles { .. } => return error.to_string(),
    };
    let path = azami_config::diagnostic_path(path);
    let path = crate::formation::escape_terminal_text(&path.to_string_lossy(), false);
    let (line, setting) = location.map_or_else(Default::default, |(line, setting)| {
        (line.to_string(), setting)
    });
    crate::diagnostics::render(
        language,
        key,
        &[
            ("path", MessageValue::Text(&path)),
            ("line", MessageValue::Text(&line)),
            ("setting", MessageValue::Text(setting)),
        ],
    )
}

fn message_key_for_code(code: &str) -> String {
    format!("cli-error-{}", code.replace('_', "-"))
}

const fn protected_state_classification(help: &str) -> (&'static str, bool, &str, u8) {
    ("local_protected_state_unsupported", false, help, 69)
}

fn input_lease_remaining_seconds(deadline: i64, now: SystemTime) -> Option<u64> {
    let deadline = u128::try_from(deadline).ok()?;
    let now = now.duration_since(UNIX_EPOCH).ok()?.as_millis();
    u64::try_from(deadline.saturating_sub(now).div_ceil(1_000)).ok()
}

fn run_guidance(error: ClientError, action: RecoveryAction, help: &'static str) -> &'static str {
    match action {
        RecoveryAction::InspectConfiguration
        | RecoveryAction::RestoreEnrollment
        | RecoveryAction::RestoreMember => "azami config show",
        RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => "azami --version",
        _ => match error.code() {
            "run_actor_required" | "run_not_found" => "azami config show",
            "ledger_event_kind_unavailable" => "azami server show",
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
        "member-delete" => "azami member delete --help",
        "member-rebind" => "azami member move --help",
        "member-restart" => "azami member move --help",
        "start" => "azami team create --help",
        "rename" => "azami team rename --help",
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
            "azami member show --help",
        ),
        Stage::ObservationMissing => (
            Reason::MemberObservationUnavailable,
            "cli-member-observation-missing",
            "azami node show",
        ),
        Stage::ObservationUnavailable(_) => (
            Reason::MemberObservationUnavailable,
            "cli-member-observation-unavailable",
            "azami node show",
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
            "azami node show",
        ),
        Stage::ExchangeTimedOut => (
            Reason::MemberExchangeTimedOut,
            "cli-member-exchange-rpc-timeout",
            "azami node show",
        ),
        Stage::VerificationTimedOut(_) => (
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
        "ledger_read" | "ledger_history_unreadable" => Some("azami server show"),
        "worker_retirement_pending"
        | "worker_retirement_stale"
        | "worker_retirement_unsupported" => Some("azami node show"),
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
            "azami server show",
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
            write!(
                formatter,
                "\n{}",
                crate::task_wait::after_argument(cursor, cfg!(windows))
            )?;
        }
        Ok(())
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
    #[error("the terminal adapter registration could not be verified")]
    AdapterRegistrationUnverified,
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
            Self::AdapterRegistrationUnverified => "service_adapter_registration_unverified",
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
    #[error("The configured Server URL differs from the requested Server.")]
    ConfiguredOrigin { sources: String },
    #[error("Code registration requires HTTPS.")]
    HttpsRequired,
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
    #[error("Delete the existing Node registration before switching Servers.")]
    WorkerOriginSwitch { sources: Option<String> },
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
            Self::Origin | Self::ConfiguredOrigin { .. } => {
                ("enrollment_origin_mismatch", false, 2)
            }
            Self::HttpsRequired => ("enrollment_https_required", false, 2),
            Self::Store => ("enrollment_store_unconfirmed", true, 5),
            Self::WorkerCredentialSave => {
                ("enrollment_worker_credential_save_unconfirmed", true, 5)
            }
            Self::Busy => ("enrollment_slot_busy", true, 5),
            Self::PendingScope => ("enrollment_pending_scope", false, 5),
            Self::Replacement => ("enrollment_worker_replacement_required", false, 5),
            Self::WorkerOrigin | Self::WorkerOriginSwitch { .. } => {
                ("enrollment_worker_origin_changed", false, 5)
            }
            Self::WorkerIdentity => ("enrollment_worker_identity_unconfirmed", false, 5),
            Self::Inactive => ("enrollment_inactive", false, 5),
            Self::CodeExpired => ("enrollment_code_expired", false, 5),
            Self::ApprovalPending => ("enrollment_approval_pending", true, 5),
        }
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
                "azami setup --help",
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
