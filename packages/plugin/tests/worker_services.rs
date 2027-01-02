use azami_plugin::{
    ContinuityLost, HandoffEvidence, HookRegistry, HostFuture, HostUnavailable, ObservationChange,
    ObservationSnapshot, ObservationSubscription, ObservationUpdates, PaneObservation, Plugin,
    ProviderSettings, ServerStarted, ServerStartedCallback, Submission, SubmissionOutcome,
    TargetId, WorkerHost, WorkerProvider,
};
use std::future::Future;
use std::num::NonZeroU64;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

struct ExistingPlugin;

impl Plugin for ExistingPlugin {
    fn name(&self) -> &'static str {
        "existing"
    }

    fn register(&self, hooks: &mut dyn HookRegistry) {
        hooks.on_server_started(
            azami_plugin::DEFAULT_PRIORITY,
            Box::new(|event| assert_eq!(event.listen, "test")),
        );
    }
}

#[derive(Default)]
struct Hooks(Option<ServerStartedCallback>);

impl HookRegistry for Hooks {
    fn on_server_started(&mut self, priority: i32, callback: ServerStartedCallback) {
        assert_eq!(priority, azami_plugin::DEFAULT_PRIORITY);
        self.0 = Some(callback);
    }
}

#[test]
fn existing_hook_only_plugin_registers_without_worker_services() {
    let plugin: &dyn Plugin = &ExistingPlugin;
    let mut hooks = Hooks::default();
    plugin.register(&mut hooks);
    assert_eq!(plugin.name(), "existing");
    hooks.0.unwrap()(&ServerStarted {
        listen: String::from("test"),
    });
}

struct TestProvider;

impl WorkerProvider for TestProvider {
    fn activate(&self, settings: ProviderSettings) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
        assert_eq!(settings.delivery_deadline_ms().get(), 75);
        Ok(Box::new(TestHost))
    }
}

struct TestHost;

impl WorkerHost for TestHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(async {
            Ok(ObservationSubscription {
                initial: ObservationSnapshot {
                    panes: vec![PaneObservation {
                        alternate_target_id: None,
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        target: TargetId("pane".into()),
                        window_id: Some("window".into()),
                        workspace_id: None,
                        label: Some("Terminal".into()),
                        session: None,
                    }],
                },
                updates: Box::new(TestUpdates(false)),
            })
        })
    }

    fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(async { SubmissionOutcome::Unavailable })
    }

    fn submit_to_window<'a>(
        &'a self,
        submission: Submission<'a>,
        expected_window_id: &'a str,
    ) -> HostFuture<'a, SubmissionOutcome> {
        assert_eq!(submission.target.0, "pane");
        assert_eq!(expected_window_id, "window");
        Box::pin(async {
            SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                socket_process: None,
                receipt_id: None,
                observed_at: None,
            })
        })
    }
}

struct TestUpdates(bool);

impl ObservationUpdates for TestUpdates {
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            if std::mem::replace(&mut self.0, true) {
                Err(ContinuityLost::Disconnected)
            } else {
                Ok(ObservationChange::PaneRemoved(TargetId("pane".into())))
            }
        })
    }
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("test provider should return immediately"),
    }
}

#[test]
fn worker_can_use_a_provider_through_the_public_contract() {
    let provider: &dyn WorkerProvider = &TestProvider;
    let host: Arc<dyn WorkerHost> = provider
        .activate(ProviderSettings::new(NonZeroU64::new(75).unwrap()))
        .unwrap()
        .into();
    let mut observed = ready(host.observe()).unwrap();
    let target = &observed.initial.panes[0].target;
    assert_eq!(
        ready(observed.updates.next()),
        Ok(ObservationChange::PaneRemoved(target.clone()))
    );
    assert_eq!(
        ready(observed.updates.next()),
        Err(ContinuityLost::Disconnected)
    );

    let result = ready(host.submit(Submission {
        target,
        expected_session: &azami_plugin::SessionId("session".into()),
        text: "hello",
        deadline: std::time::Instant::now(),
    }));
    assert_eq!(result, SubmissionOutcome::Unavailable);
    let window = observed.initial.panes[0].window_id.as_deref().unwrap();
    let result = ready(WorkerHost::submit_to_window(
        &host,
        Submission {
            target,
            expected_session: &azami_plugin::SessionId("session".into()),
            text: "hello",
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(1),
        },
        window,
    ));
    assert!(matches!(result, SubmissionOutcome::ConfirmedHandoff(_)));
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn continuing_a_window_requires_both_a_confirmed_exit_and_a_matching_resume() {
    use azami_plugin::{
        unix_process::{process_stamp, worker_effective_uid},
        worker::{EndedWindow, WindowFollow, follow_window},
    };

    let pid = std::process::id();
    let uid = worker_effective_uid().unwrap();
    let (generation, _) = process_stamp(pid, uid).unwrap();
    let live = (pid, generation);
    let ended = (pid, NonZeroU64::new(generation.get() - 1).unwrap());
    let window = |id: &str| EndedWindow {
        destination_alias: None,
        pane_id: id.into(),
        session_id: "conversation".into(),
        window_id: id.into(),
    };

    let native_window = |start: NonZeroU64| EndedWindow {
        session_id: format!("claude:tty:{pid}:{start}:conversation"),
        ..window("same")
    };
    let mut same_terminal = std::collections::HashMap::new();
    follow_window(
        &mut same_terminal,
        "conversation",
        ended,
        || native_window(ended.1),
        true,
        uid,
    );
    assert_eq!(
        follow_window(
            &mut same_terminal,
            "conversation",
            live,
            || native_window(live.1),
            true,
            uid,
        ),
        Some(Box::new(native_window(ended.1)))
    );

    let mut still_live = std::collections::HashMap::new();
    follow_window(
        &mut still_live,
        "conversation",
        live,
        || native_window(live.1),
        true,
        uid,
    );
    assert_eq!(
        follow_window(
            &mut still_live,
            "conversation",
            ended,
            || native_window(ended.1),
            true,
            uid,
        ),
        None,
        "a second process in the same terminal cannot displace a live predecessor",
    );

    let mut running = std::collections::HashMap::new();
    let mut closed = std::collections::HashMap::new();
    let advance = |history: &mut std::collections::HashMap<&'static str, WindowFollow>,
                   process,
                   pane: &str,
                   matching| {
        follow_window(
            history,
            "conversation",
            process,
            || window(pane),
            matching,
            uid,
        )
    };
    advance(&mut running, live, "old", true);
    assert_eq!(advance(&mut running, ended, "new", true), None);
    advance(&mut closed, ended, "old", true);
    assert_eq!(advance(&mut closed, live, "new", false), None);
    assert_eq!(
        advance(&mut closed, live, "new", true),
        Some(Box::new(window("old")))
    );

    // A host can rename the window of a running agent. The earlier move is over then.
    let mut renamed = std::collections::HashMap::new();
    advance(&mut renamed, ended, "old", true);
    assert!(advance(&mut renamed, live, "new", true).is_some());
    let renumbered = follow_window(
        &mut renamed,
        "conversation",
        live,
        || EndedWindow {
            window_id: "renumbered".into(),
            ..window("new")
        },
        true,
        uid,
    );
    assert!(renumbered.is_none());

    // While a host closes, it can outlast the terminal of a running agent and list that
    // agent at its own address. The seat is still at the address published first.
    let mut closing = std::collections::HashMap::new();
    advance(&mut closing, ended, "terminal", true);
    advance(&mut closing, ended, "host", true);
    assert_eq!(
        advance(&mut closing, live, "next", true),
        Some(Box::new(window("terminal")))
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_recorded_window_keeps_its_conversation_until_its_own_agent_ends() {
    use azami_plugin::{
        unix_process::{process_stamp, worker_effective_uid},
        worker::{EndedWindow, RecordedProcess, RecordedWindow, WindowFollow, follow_window},
    };

    let uid = worker_effective_uid().unwrap();
    let shell_pid = std::process::id();
    let shell = (shell_pid, process_stamp(shell_pid, uid).unwrap().0);
    let launch = || {
        let child = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let process = (child.id(), process_stamp(child.id(), uid).unwrap().0);
        (child, process)
    };
    let window = |id: &str| EndedWindow {
        destination_alias: None,
        pane_id: id.into(),
        session_id: "conversation".into(),
        window_id: id.into(),
    };
    let (mut agent, agent_process) = launch();
    let (mut other, other_process) = launch();
    let record = || {
        std::collections::HashMap::from([(
            "conversation",
            WindowFollow::from_record(RecordedWindow {
                window: window("seat"),
                process: RecordedProcess::Started(shell),
                conversation: None,
            })
            .unwrap(),
        )])
    };
    let observe = |history: &mut _, process, pane: &str| {
        follow_window(history, "conversation", process, || window(pane), true, uid)
    };

    // The seated agent was seen, so its own exit decides even while the shell stays open.
    let mut seen = record();
    let first = observe(&mut seen, other_process, "other");
    let seated = observe(&mut seen, agent_process, "seat");
    let both_open = observe(&mut seen, other_process, "other");
    // The seated agent was never seen, so only the recorded shell counts.
    let mut unseen = record();
    agent.kill().unwrap();
    agent.wait().unwrap();
    let after_exit = observe(&mut seen, other_process, "other");
    let shell_open = observe(&mut unseen, other_process, "other");
    other.kill().unwrap();
    other.wait().unwrap();

    assert_eq!((first, seated, both_open), (None, None, None));
    assert_eq!(after_exit, Some(Box::new(window("seat"))));
    assert_eq!(shell_open, None, "the recorded shell was still open");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn an_unconfirmed_resume_in_the_same_pane_still_names_the_latest_window() {
    use azami_plugin::{
        unix_process::{process_stamp, worker_effective_uid},
        worker::{EndedWindow, follow_window},
    };

    let uid = worker_effective_uid().unwrap();
    let launch = || {
        let child = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let process = (child.id(), process_stamp(child.id(), uid).unwrap().0);
        (child, process)
    };
    let mut history = std::collections::HashMap::new();
    let mut observe = |process, pane: &str, window: &str, can_follow| {
        let binding = || EndedWindow {
            destination_alias: None,
            pane_id: pane.into(),
            session_id: "conversation".into(),
            window_id: window.into(),
        };
        follow_window(
            &mut history,
            "conversation",
            process,
            binding,
            can_follow,
            uid,
        )
    };
    let (mut first, first_process) = launch();
    let (mut second, second_process) = launch();
    let (mut third, third_process) = launch();
    assert!(observe(first_process, "pane", "before", true).is_none());

    // The running agent keeps its window, whatever an unconfirmed one reports.
    assert!(observe(second_process, "pane", "restarted", false).is_none());
    first.kill().unwrap();
    first.wait().unwrap();
    assert!(observe(second_process, "pane", "restarted", false).is_none());
    second.kill().unwrap();
    second.wait().unwrap();

    let moved = observe(third_process, "elsewhere", "new", true);
    third.kill().unwrap();
    third.wait().unwrap();
    assert_eq!(moved.unwrap().window_id, "restarted");
}

#[cfg(target_os = "macos")]
#[test]
fn a_launch_from_before_the_boot_ended_even_if_another_user_has_its_pid() {
    use azami_plugin::unix_process::{LaunchState, launch_state, worker_effective_uid};
    use std::num::NonZeroU64;

    let uid = worker_effective_uid().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let now = NonZeroU64::new(u64::try_from(now.as_micros()).unwrap()).unwrap();
    // PID 1 belongs to root, so this user cannot read when it started.
    assert_eq!(launch_state((1, NonZeroU64::MIN), uid), LaunchState::Ended);
    assert_eq!(launch_state((1, now), uid), LaunchState::Unknown);
}
