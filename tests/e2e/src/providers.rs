use std::{future::Future, pin::Pin};

use crate::{Member, Result, World};

pub(crate) mod claude;
pub(crate) mod codex;

type LaunchResult<'a> = Pin<Box<dyn Future<Output = Result<Member>> + 'a>>;
type Launch = for<'a> fn(&'a World, &'a str, &'a [(&'a str, &'a str)]) -> LaunchResult<'a>;

pub struct Provider {
    pub name: &'static str,
    launch: Launch,
}

impl Provider {
    pub async fn start(&self, world: &World, name: &str) -> Result<Member> {
        self.start_with(world, name, &[]).await
    }

    pub async fn start_with(
        &self,
        world: &World,
        name: &str,
        environment: &[(&str, &str)],
    ) -> Result<Member> {
        (self.launch)(world, name, environment).await
    }
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        name: "Claude",
        launch: |world, name, environment| Box::pin(claude::start(world, name, environment)),
    },
    Provider {
        name: "Codex",
        launch: |world, name, environment| Box::pin(codex::start(world, name, environment)),
    },
];
