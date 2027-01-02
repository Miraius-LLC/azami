use std::{io, path::Path};

use crate::{Result, providers::Provider};

pub mod agy;
mod member;
pub use member::delete::delete_from_fixture;
pub use member::r#move::replace_live_agent;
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
            let existing = run!("E19 member move", member::r#move::run);
            let forward =
                member::r#move::replace_agents(binary, peer, sender, receiver, sender).await;
            let reverse =
                member::r#move::replace_agents(binary, peer, sender, sender, receiver).await;
            existing.and(forward).and(reverse)
        }
        "member/resume-elsewhere" => run!(
            "K2d resume in a new terminal",
            member::show::resume_in_new_window
        ),
        "member/replace-agent" => run!(
            "K2e open another agent in the same terminal",
            member::show::open_another_agent
        ),
        "member/reject-nested-agent" => run!(
            "run commands from another agent inside the seated window",
            member::show::reject_nested_agent
        ),
        "member/resume-before-closing" => run!(
            "resume before closing the first window",
            member::show::resume_before_closing
        ),
        "member/resume-before-worker-restart" => run!(
            "resume before the Worker restarts and the first window closes",
            member::show::resume_before_restart
        ),
        "member/resume-beside-shell" => run!(
            "resume beside the first window's shell after a Worker restart",
            member::show::resume_beside_shell
        ),
        "member/resume-while-worker-stopped" => run!(
            "resume in a new terminal while the Worker is stopped",
            member::show::resume_while_worker_stopped
        ),
        "member/reject-other-conversation" => {
            run!("E20 close the terminal", member::show::close_window)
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
                println!("SKIP E21/K2a: ordinary terminal relaunch is only wired for substitutes");
                return clear;
            }
            let agent = run!("E21 end the agent", member::show::end_agent);
            let same = run!(
                "K2a resume in the same terminal",
                member::show::resume_in_same_window
            );
            agent.and(same).and(clear)
        }
        "team/close" => run!("E22 team close and seat again", team::close::run),
        _ => Err(io::Error::other(format!("unknown departure scenario {selection}")).into()),
    }
}
