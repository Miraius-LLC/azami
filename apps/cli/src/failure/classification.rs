use super::*;

impl Failure {
    pub(super) fn classification(&self) -> (&'static str, bool, &str, u8) {
        match self {
            Self::LegacyOperatorTokenConfigured => (
                "legacy_operator_token_configured",
                false,
                "azami setup --help",
                78,
            ),
            Self::SameCommandRetry { .. } => unreachable!("handled above"),
            Self::LocalProtectedStateUnsupported { next_command } => {
                protected_state_classification(next_command)
            }
            Self::CoordinatorRecovery { error, next, .. } => match error {
                CoordinatorRecoveryFailure::Ineligible => {
                    ("coordinator_recovery_ineligible", false, next, 5)
                }
                CoordinatorRecoveryFailure::Changed => {
                    ("coordinator_recovery_changed", false, next, 5)
                }
                CoordinatorRecoveryFailure::Unknown => {
                    ("coordinator_recovery_unknown", false, next, 9)
                }
            },
            Self::Reconnect { error, .. } => (
                error.code(),
                error.retry_safe(),
                "azami member move --help",
                5,
            ),
            Self::Message(error) => error.classification(),
            Self::MessageLookupWithWriteInput => {
                ("invalid_arguments", false, "azami message write --help", 2)
            }
            Self::TeamCreateSeatsWithoutFormation => {
                ("invalid_arguments", false, "azami member add --help", 2)
            }
            Self::TeamCreateWindowSeated { next, .. } => {
                ("team_create_window_seated", false, next.as_str(), 5)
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
                    "azami team list"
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
            Self::TaskCloseTargetIdRequired { inspect } => {
                ("task_close_target_id_required", false, inspect.as_str(), 2)
            }
            Self::NoTaskReadyToClose => ("task_selection_no_match", false, "azami team show", 2),
            Self::TaskCloseAmbiguous { .. } | Self::ReadTaskAmbiguous { .. } => {
                ("task_selection_ambiguous", false, "azami task list", 2)
            }
            Self::ReadSeatAmbiguous { .. } => {
                ("member_selection_ambiguous", false, "azami member show", 2)
            }
            Self::PositionalTeamAmbiguous { help, .. } => {
                ("member_selection_ambiguous", false, help, 2)
            }
            Self::TaskSelection(error) => (error.code(), false, "azami task list", 2),
            Self::MemberSelection(error) => (error.code(), false, "azami member show", 2),
            Self::UnseatedRead {
                missing_pane: true,
                window_read,
            } => (
                "client_member_credential_rejected",
                false,
                window_read.next_command(),
                15,
            ),
            Self::UnseatedRead {
                missing_pane: false,
                window_read,
            } => (
                "member_selection_no_match",
                false,
                window_read.next_command(),
                2,
            ),
            Self::ExplicitTeamSeatUnavailable { inspect } => {
                ("member_selection_no_match", false, inspect.as_str(), 2)
            }
            Self::MemberDisplayTargetNotFound { inspect } => {
                ("member_selection_no_match", false, inspect.as_str(), 2)
            }
            Self::ReportTaskRequired => ("missing_target", false, "azami task write --help", 2),
            Self::RebindMemberNotFound { inspect } => {
                ("member_rebind_target_not_found", false, inspect.as_str(), 2)
            }
            Self::TaskWaitContext { .. }
            | Self::CoordinatorRecoveryNeedsMove(_)
            | Self::PendingPaneList(_)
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
                ("service_activation_busy", true, "azami node add SERVER", 5)
            }
            Self::Service(error @ ServiceFailure::WorkerPathEmpty) => {
                (error.code(), false, "azami node add SERVER", 5)
            }
            Self::Service(error @ ServiceFailure::ProviderUnavailable) => {
                (error.code(), false, "azami node show", 5)
            }
            Self::Service(error @ ServiceFailure::ProviderTargetUnverified) => {
                (error.code(), false, "azami node add --help", 5)
            }
            Self::Service(
                error @ (ServiceFailure::AdapterRestartRequired
                | ServiceFailure::AdapterStartFailed),
            ) => (error.code(), true, "azami worker restart", 5),
            Self::Service(error @ ServiceFailure::ReceiptSocketPathTooLong { .. }) => {
                (error.code(), false, "azami worker --help", 78)
            }
            Self::Service(error) => (error.code(), false, "azami node show", 5),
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
            Self::MemberAddNoEligibleWindow => {
                ("window_selection_no_match", false, "azami pane list", 2)
            }
            Self::MemberAddAmbiguousRole { .. } => (
                "role_selection_ambiguous",
                false,
                "azami member add --help",
                2,
            ),
            Self::MemberAddAmbiguousWindow { .. } => {
                ("window_selection_ambiguous", false, "azami pane list", 2)
            }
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
            Self::SeatingWindowOccupied { move_command, .. } => {
                ("seating_window_occupied", false, move_command.as_str(), 5)
            }
            Self::TaskInputUnresolved {
                inspect_command,
                member_has_open_tasks,
                ..
            } => (
                if *member_has_open_tasks {
                    "member_has_open_assignments"
                } else {
                    "delivery_input_unresolved"
                },
                false,
                inspect_command.as_str(),
                5,
            ),
            Self::TaskWaitReportsRead { error, command } => {
                client_classification(*error, Some(command), |action| {
                    run_guidance(*error, action, "azami task wait --help")
                })
            }
            Self::TaskReportsRead { error, command } if error.explicitly_requires_team_actor() => {
                (error.code(), false, command.as_str(), error.exit_code())
            }
            Self::TaskReportsRead { error, command } => {
                client_classification(*error, Some(command), |action| {
                    run_guidance(*error, action, "azami task read --help")
                })
            }
            Self::MemberDeleteTargetNotFound { inspect, .. } => {
                ("invalid_arguments", false, inspect, 2)
            }
            Self::InvalidSeatingSelection {
                subcommand: "start",
            } => ("invalid_arguments", false, "azami pane list --help", 2),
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
            Self::AgentLaunch { .. } => {
                ("agent_launch_failed", false, "azami agent create --help", 1)
            }
            Self::InvalidConfiguration { .. } | Self::MissingFormationServerOrigin => {
                ("invalid_configuration", false, "azami config show", 78)
            }
            Self::ServerConfiguration { check_command, .. } => (
                "server_configuration_invalid",
                false,
                check_command.as_str(),
                78,
            ),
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
                    .unwrap_or("azami server start --help"),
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
            Self::HookInstallUnsupported => (
                "hook_install_unsupported",
                false,
                "azami hooks uninstall --help",
                2,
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
            Self::ServerRestartUnavailable { check_command } => (
                "server_restart_unavailable",
                false,
                check_command.as_str(),
                1,
            ),
            Self::ReadinessStarting { retry_command } => {
                ("readiness_starting", true, retry_command.as_str(), 16)
            }
            Self::Worker {
                error,
                retry_command,
            } => client_classification(*error, *retry_command, |action| match action {
                RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => "azami --version",
                RecoveryAction::RestoreEnrollment => "azami setup --help",
                RecoveryAction::InspectConfiguration
                | RecoveryAction::RestoreMember
                | RecoveryAction::RetrySameOperation
                | RecoveryAction::InspectOutcome
                | RecoveryAction::InteractWithAgent => "azami worker --help",
            }),
            Self::WorkerCredentialStore => {
                ("invalid_configuration", false, "azami setup --help", 78)
            }
            Self::WorkerEnrollmentMissing | Self::WorkerSavedCredentialRejected => (
                ClientError::AuthenticationFailed.code(),
                false,
                "azami node add --help",
                ClientError::AuthenticationFailed.exit_code(),
            ),
            Self::WorkerOriginSaveFailed(_) => (
                "worker_origin_save_failed",
                false,
                "azami node add --help",
                78,
            ),
            Self::WorkerEnrollmentBusy => {
                ("worker_enrollment_busy", true, "azami node add --help", 75)
            }
            Self::OperatorTokenInputCancelled { next_command } => {
                ("worker_input_cancelled", true, *next_command, 130)
            }
            Self::OperatorTokenInputFailed { next_command } => {
                ("worker_input_failed", true, *next_command, 74)
            }
            Self::WorkerInputCancelled => {
                ("worker_input_cancelled", true, "azami node add --help", 130)
            }
            Self::WorkerInputFailed => ("worker_input_failed", true, "azami node add --help", 74),
            Self::SetupLanguageSave { .. } => {
                ("setup_language_save", false, "azami config show", 78)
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
            Self::UnknownPlugin { .. } => ("unknown_plugin", false, "azami plugin --help", 2),
            Self::PluginUnavailable { .. } => {
                ("plugin_unavailable", false, "azami plugin --help", 5)
            }
            Self::PluginWorkerConfigMismatch { next, .. } => {
                ("plugin_worker_config_mismatch", false, next.as_str(), 5)
            }
            Self::PluginWorkerStopUnconfirmed { next, .. } => {
                ("plugin_worker_stop_unconfirmed", false, next.as_str(), 5)
            }
            Self::SetupIncomplete { .. } => ("setup_incomplete", false, "azami setup --help", 5),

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
                default_client_guidance(action, inspect, "azami config show", "azami config show")
            }),
            Self::MissingOperatorCredential => (
                "client_authentication_failed",
                false,
                "azami config show",
                12,
            ),
            Self::NodeCredentialSave { error, resume } => {
                use azami_config::{CredentialError, KeyringError};
                let (code, next, exit) = match error {
                    CredentialError::InvalidToken => {
                        ("node_credential_invalid", "azami setup --help", 2)
                    }
                    CredentialError::Keyring(KeyringError::MacWrite { .. }) => {
                        ("node_credential_save_unconfirmed", "azami config show", 78)
                    }
                    CredentialError::Keyring(KeyringError::WriteUnconfirmed) => {
                        ("node_credential_save_unconfirmed", "azami node show", 78)
                    }
                    _ => ("node_credential_save_failed", "azami setup --help", 78),
                };
                (code, false, resume.as_deref().unwrap_or(next), exit)
            }
            Self::OperatorConnection(error) => {
                client_classification(*error, None, |action| match action {
                    RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => {
                        "azami --version"
                    }
                    _ => "azami config show",
                })
            }
            Self::MemberPreparationTimedOut { .. } => {
                ("client_deadline_exceeded", false, "azami member show", 7)
            }
            Self::MemberConnection(error @ ClientError::MemberBinding(stage)) => (
                error.code(),
                matches!(
                    stage,
                    MemberBindingFailure::ObservationUnavailable(_)
                        | MemberBindingFailure::VerificationTimedOut
                ),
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
                    RecoveryAction::RestoreEnrollment => "azami setup --help",
                    RecoveryAction::RestoreMember
                    | RecoveryAction::RetrySameOperation
                    | RecoveryAction::InspectOutcome
                    | RecoveryAction::InteractWithAgent => "azami worker --help",
                    RecoveryAction::UpdateClient | RecoveryAction::CheckVersion => {
                        "azami --version"
                    }
                    RecoveryAction::InspectConfiguration => "azami config show",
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
                subcommand: "close",
                ..
            } if error.code() == "assignment_result_required" => {
                client_classification(*error, None, |_| command)
            }
            Self::RunWrite {
                error,
                inspect_command: Some(command),
                subcommand: "member-delete",
                ..
            } if matches!(
                error.code(),
                "member_has_open_assignments"
                    | "coordinator_role_required"
                    | "role_occupant_changed"
                    | "seating_plan_stale"
                    | "seating_plan_conflict"
            ) =>
            {
                client_classification(*error, None, |_| command)
            }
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
                || matches!(
                    error.code(),
                    "ledger_command_conflict"
                        | "run_has_open_assignments"
                        | "closure_seats_changed"
                ) =>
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
        }
    }
}
