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
    team::{Conversation, one_input},
    world::successful_cli_output,
};

pub(crate) type Submit<'a> = dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> + 'a;
type Inputs = fn(&Path) -> io::Result<Vec<ConversationInput>>;

pub struct RealConversation<'a> {
    profile: PathBuf,
    inputs: Inputs,
    model: LocalModel,
    control: Control,
    submit: Box<Submit<'a>>,
    deadline: Instant,
}

impl<'a> RealConversation<'a> {
    pub fn new(
        profile: PathBuf,
        inputs: Inputs,
        model: LocalModel,
        control: Control,
        submit: Box<Submit<'a>>,
        deadline: Instant,
    ) -> Self {
        Self {
            profile,
            inputs,
            model,
            control,
            submit,
            deadline,
        }
    }

    pub fn inputs(&self) -> io::Result<Vec<ConversationInput>> {
        (self.inputs)(&self.profile)
    }

    fn input_count(&self, matches: impl Fn(&str) -> usize) -> Result<bool> {
        one_input(
            self.inputs()?
                .iter()
                .map(|input| matches(&input.text))
                .sum(),
        )
    }

    async fn cli_response(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let prompt = crate::trace::Signal::begin("fixture control prompt");
        let marker = format!("Run the fixture CLI tool {}", uuid::Uuid::new_v4());
        self.model
            .state
            .command(marker.clone(), self.control.tool().into());
        timeout_at(self.deadline, (self.submit)(marker)).await??;
        prompt.seen("control prompt submitted to the terminal");
        self.control.invoke(args, stdin, self.deadline).await
    }
}

impl Conversation for RealConversation<'_> {
    async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        successful_cli_output(args, &self.cli_response(args, stdin).await?)
    }

    async fn shows_once(&self, marker: &str) -> Result<()> {
        let signal = crate::trace::Signal::begin("complete conversation input");
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(8));
        timeout_at(deadline, async {
            // The model request and the agent's transcript may be written in either order.
            let mut flush = tokio::time::interval(Duration::from_millis(20));
            loop {
                if self.input_count(|text| usize::from(text.contains(marker)))? {
                    signal.seen("matching input recorded");
                    return Ok(());
                }
                tokio::select! {
                    () = self.model.state.input_changed.notified() => {}
                    _ = flush.tick() => {}
                }
            }
        })
        .await
        .map_err(|_| {
            signal.missing();
            io::Error::other("recorded input did not reach the real conversation")
        })?
    }

    fn has_input_line(&self, body: &str) -> Result<bool> {
        self.input_count(|text| text.lines().filter(|line| *line == body).count())
    }
}
