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
use crate::{Result, team::Conversation};

type Submit<'a> = dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> + 'a;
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

    fn input_count(&self, matches: impl Fn(&str) -> bool) -> Result<bool> {
        let count = self
            .inputs()?
            .into_iter()
            .filter(|input| matches(&input.text))
            .count();
        match count {
            0 => Ok(false),
            1 => Ok(true),
            n => Err(io::Error::other(format!("real conversation received {n} copies")).into()),
        }
    }
}

impl Conversation for RealConversation<'_> {
    async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let marker = format!("Run the fixture CLI tool {}", uuid::Uuid::new_v4());
        self.model
            .state
            .command(marker.clone(), self.control.tool().into());
        timeout_at(self.deadline, (self.submit)(marker)).await??;
        let response = self.control.invoke(args, stdin, self.deadline).await?;
        if response["status"] != 0 {
            return Err(io::Error::other(format!("{args:?}: {}", response["stderr"])).into());
        }
        let stdout = response["stdout"]
            .as_str()
            .ok_or_else(|| io::Error::other("the real agent tool did not return stdout"))?;
        Ok(serde_json::from_str(stdout)?)
    }

    async fn shows_once(&self, marker: &str) -> Result<()> {
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(8));
        timeout_at(deadline, async {
            // The model request and the agent's transcript may be written in either order.
            let mut flush = tokio::time::interval(Duration::from_millis(20));
            loop {
                if self.contains(marker)? {
                    return Ok(());
                }
                tokio::select! {
                    () = self.model.state.input_changed.notified() => {}
                    _ = flush.tick() => {}
                }
            }
        })
        .await
        .map_err(|_| io::Error::other("recorded input did not reach the real conversation"))?
    }

    fn contains(&self, marker: &str) -> Result<bool> {
        self.input_count(|text| text.contains(marker))
    }

    fn has_input_line(&self, body: &str) -> Result<bool> {
        self.input_count(|text| text.lines().any(|line| line == body))
    }
}
