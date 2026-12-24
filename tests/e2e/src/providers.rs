use std::{future::Future, pin::Pin};

use crate::{Member, Result, World};

mod claude;
mod codex;

type Launch = for<'a> fn(&'a World, &'a str) -> Pin<Box<dyn Future<Output = Result<Member>> + 'a>>;

pub struct Provider {
    pub name: &'static str,
    pub start: Launch,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        name: "Claude",
        start: |world, name| Box::pin(claude::start(world, name)),
    },
    Provider {
        name: "Codex",
        start: |world, name| Box::pin(codex::start(world, name)),
    },
];
