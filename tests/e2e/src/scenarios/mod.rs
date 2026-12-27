use std::{io, path::Path};

use crate::{Result, providers::Provider};

mod member;
pub use member::delete::delete_from_fixture;
pub use member::r#move::{
    replace_live_agent, verify_fresh_codex_move, verify_real_fresh_codex_move,
};
pub use member::show::verify_reopened_member;
pub mod message;
pub mod pane;
pub mod server;
pub mod task;
pub mod team;
pub mod worker;

pub async fn departures(
    selection: &str,
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    macro_rules! run {
        ($name:literal, $scenario:path) => {{
            println!("RUN {}", $name);
            let result = $scenario(binary, peer, sender, receiver).await;
            match result {
                Ok(()) => {
                    println!("PASS {}", $name);
                    Ok(())
                }
                Err(error) => {
                    eprintln!("FAIL {}: {error}", $name);
                    Err(io::Error::other(format!("{}: {error}", $name)).into())
                }
            }
        }};
    }
    match selection {
        "member/add" => run!("reject an occupied Role", member::add::run),
        "member/delete" => run!("E18 member delete", member::delete::run),
        "member/move" => {
            if std::env::var_os("AZAMI_E2E_CODEX_FRESH_MOVE").is_some() {
                return run!("fresh managed Codex move", member::r#move::fresh_codex);
            }
            let existing = run!("E19 member move", member::r#move::run);
            let forward =
                member::r#move::replace_agents(binary, peer, sender, receiver, sender).await;
            let reverse =
                member::r#move::replace_agents(binary, peer, sender, sender, receiver).await;
            let resumed = member::r#move::resume_elsewhere(binary, peer, sender, receiver).await;
            existing.and(forward).and(reverse).and(resumed)
        }
        "member/show" => {
            if std::env::var_os("AZAMI_E2E_CODEX_LIFECYCLE").is_some() {
                return member::show::codex_lifecycle(binary, peer, receiver).await;
            }
            let mode = crate::world::AgentMode::selected()?;
            let clear = if receiver.supports_conversation_reset(mode) {
                run!(
                    "K2c clear the conversation",
                    member::show::clear_conversation
                )
            } else {
                println!("SKIP K2c: the provider has no conversation reset in {mode:?} mode");
                Ok(())
            };
            if mode == crate::world::AgentMode::Real {
                println!(
                    "SKIP E20/E21/K2a/K2d: ordinary terminal relaunch is only wired for substitutes"
                );
                return clear;
            }
            let window = run!("E20 close the terminal", member::show::close_window);
            let agent = run!("E21 end the agent", member::show::end_agent);
            let same = run!(
                "K2a resume in the same terminal",
                member::show::resume_in_same_window
            );
            let other = run!(
                "K2d resume in a new terminal",
                member::show::resume_in_new_window
            );
            window.and(agent).and(same).and(clear).and(other)
        }
        "team/close" => run!("E22 team close and seat again", team::close::run),
        _ => Err(io::Error::other(format!("unknown departure scenario {selection}")).into()),
    }
}
