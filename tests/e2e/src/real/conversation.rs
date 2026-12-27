//! The same public CLI and conversation checks for a real agent in any terminal.

use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};

use serde_json::Value;
use tokio::time::{Instant, timeout_at};

use super::{Control, ConversationInput, LocalModel};
use crate::{
    Result,
    team::{Conversation, DEFAULT_INPUT_TIMEOUT, one_input},
    world::{SceneDeadline, successful_cli_output},
};

pub(crate) type Submit<'a> = dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> + 'a;
pub type TurnFinished = fn(&Path, &str) -> io::Result<bool>;

type SessionIdentity = fn(&Path, &str) -> Result<uuid::Uuid>;

type Inputs = fn(&Path) -> io::Result<Vec<ConversationInput>>;

pub struct RealConversation<'a> {
    profile: PathBuf,
    inputs: Inputs,
    model: LocalModel,
    control: Control,
    submit: Box<Submit<'a>>,
    deadline: SceneDeadline,
    input_timeout: Duration,
    turn_finished: Option<TurnFinished>,
    last_prompt: Option<String>,
    rollout_suffix: Option<String>,
    session_identity: Option<SessionIdentity>,
}

impl<'a> RealConversation<'a> {
    pub fn new(
        profile: PathBuf,
        inputs: Inputs,
        model: LocalModel,
        control: Control,
        submit: Box<Submit<'a>>,
        deadline: impl Into<SceneDeadline>,
    ) -> Self {
        Self {
            profile,
            inputs,
            model,
            control,
            submit,
            deadline: deadline.into(),
            input_timeout: DEFAULT_INPUT_TIMEOUT,
            turn_finished: None,
            last_prompt: None,
            rollout_suffix: None,
            session_identity: None,
        }
    }

    pub fn with_turn_completion(mut self, finished: TurnFinished) -> Self {
        self.turn_finished = Some(finished);
        self
    }

    pub fn with_input_timeout(mut self, timeout: Duration) -> Self {
        self.input_timeout = timeout;
        self
    }

    pub(crate) async fn hold_model_response(
        &self,
        prompt: &str,
        marker: &str,
    ) -> Result<std::sync::Arc<super::TurnHold>> {
        self.wait_for_cli_turn().await?;
        let hold = self.model.state.hold(marker.to_owned());
        let entered = timeout_at(
            self.deadline
                .at()
                .min(Instant::now() + Duration::from_secs(8)),
            async {
                (self.submit)(prompt.to_owned()).await?;
                hold.entered.notified().await;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
            },
        )
        .await;
        if !matches!(entered, Ok(Ok(()))) {
            hold.release.notify_one();
        }
        entered.map_err(|_| io::Error::other(format!("No model request for {prompt}")))??;
        Ok(hold)
    }

    pub(crate) fn input_timeout(&self) -> Duration {
        self.input_timeout
    }

    pub fn inputs(&self) -> io::Result<Vec<ConversationInput>> {
        let mut inputs = (self.inputs)(&self.profile)?;
        if let Some(suffix) = &self.rollout_suffix {
            inputs.retain(|input| {
                input
                    .conversation
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(suffix))
            });
        }
        Ok(inputs)
    }

    pub(crate) fn use_codex_session(&mut self, session: uuid::Uuid) {
        self.rollout_suffix = Some(format!("-{session}.jsonl"));
    }

    fn input_count(&self, matches: impl Fn(&str) -> usize) -> Result<bool> {
        one_input(
            self.inputs()?
                .iter()
                .map(|input| matches(&input.text))
                .sum(),
        )
    }

    pub(crate) fn set_session_identity(&mut self, read: SessionIdentity) {
        self.session_identity = Some(read);
    }

    pub(crate) fn control_session_id(&self) -> Result<uuid::Uuid> {
        let marker = self
            .last_prompt
            .as_deref()
            .ok_or_else(|| io::Error::other("no fixture prompt was sent"))?;
        let read = self
            .session_identity
            .ok_or_else(|| io::Error::other("the provider did not expose a session identity"))?;
        read(&self.profile, marker)
    }

    pub(crate) async fn await_turn_after(&self, text: &str) -> Result<()> {
        let finished = self
            .turn_finished
            .ok_or_else(|| io::Error::other("no turn completion observer"))?;
        let deadline = self
            .deadline
            .at()
            .min(Instant::now() + Duration::from_secs(8));
        timeout_at(deadline, async {
            let mut flush = tokio::time::interval(Duration::from_millis(20));
            while !finished(&self.profile, text)? {
                flush.tick().await;
            }
            Ok::<_, io::Error>(())
        })
        .await
        .map_err(|_| io::Error::other("the control input did not finish a turn"))??;
        Ok(())
    }

    pub(crate) async fn submit_terminal_input(&self, text: &str) -> Result<()> {
        self.wait_for_cli_turn().await?;
        timeout_at(self.deadline.limit(), (self.submit)(text.to_owned())).await?
    }

    pub(crate) async fn wait_for_cli_turn(&self) -> Result<()> {
        if let Some((finished, previous)) = self.turn_finished.zip(self.last_prompt.as_deref()) {
            let signal = crate::trace::Signal::begin("previous conversation turn");
            let finished = timeout_at(self.deadline.at(), async {
                let mut flush = tokio::time::interval(Duration::from_millis(20));
                while !finished(&self.profile, previous)? {
                    flush.tick().await;
                }
                Ok::<_, io::Error>(())
            })
            .await
            .map_err(|_| io::Error::other("previous fixture turn did not finish"));
            match &finished {
                Ok(Ok(())) => signal.seen("previous fixture turn ended"),
                _ => signal.missing(),
            }
            finished??;
        }
        Ok(())
    }

    pub(crate) async fn cli_response_after_turn(
        &mut self,
        args: &[&str],
        stdin: Option<&str>,
    ) -> Result<Value> {
        self.cli_response(args, stdin, None).await
    }

    pub(crate) async fn cli_response(
        &mut self,
        args: &[&str],
        stdin: Option<&str>,
        language: Option<&str>,
    ) -> Result<Value> {
        let prompt = crate::trace::Signal::begin("fixture control prompt");
        let marker = format!("Run the fixture CLI tool {}", uuid::Uuid::new_v4());
        self.model
            .state
            .command(marker.clone(), self.control.tool().into());
        timeout_at(self.deadline.limit(), (self.submit)(marker.clone())).await??;
        if std::env::var_os("AZAMI_E2E_TRACE_CODEX_TOOLS").is_some() {
            let command = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
            prompt.seen(&format!(
                "control prompt submitted to the terminal: {command}; {marker}"
            ));
        } else {
            prompt.seen("control prompt submitted to the terminal");
        }
        self.last_prompt = Some(marker.clone());
        self.control.invoke(args, stdin, self.deadline.at(), language).await.map_err(|error| {
            let transcript = self.inputs().map(|inputs| inputs.iter().any(|input| input.text.contains(&marker)));
            let model = self.model.state.has_read(&marker);
            io::Error::other(format!("{args:?}: {error}; prompt in transcript: {transcript:?}; prompt reached model: {model}")).into()
        })
    }
}

impl Conversation for RealConversation<'_> {
    async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        self.wait_for_cli_turn().await?;
        successful_cli_output(args, &self.cli_response_after_turn(args, stdin).await?)
    }

    async fn wait_for_cli_turn(&self) -> Result<()> {
        self.wait_for_cli_turn().await
    }

    async fn invoke_after_turn(&mut self, args: &[&str]) -> Result<Value> {
        successful_cli_output(args, &self.cli_response_after_turn(args, None).await?)
    }

    async fn shows_once(&self, marker: &str) -> Result<()> {
        let deadline = self.deadline.at().min(Instant::now() + self.input_timeout);
        // The model request and the agent's transcript may be written in either order.
        let mut flush = tokio::time::interval(Duration::from_millis(20));
        crate::team::wait_for_conversation_input(
            deadline,
            || self.input_count(|text| usize::from(text.contains(marker))),
            async || {
                tokio::select! {
                    () = self.model.state.input_changed.notified() => {}
                    _ = flush.tick() => {}
                }
                Ok(())
            },
            || io::Error::other("recorded input did not reach the real conversation"),
        )
        .await
    }

    fn has_input_line(&self, body: &str) -> Result<bool> {
        self.input_count(|text| text.lines().filter(|line| *line == body).count())
    }
}
