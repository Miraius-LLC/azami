//! Query the window inventory once before waiting for the caller's publication.

use std::{io, path::Path};

use serde_json::Value;

use crate::{
    Member, Result, World,
    providers::Provider,
    trace::Signal,
    world::{
        AgentMode, departure::target_rows, failed_cli_output, formation::SeatedTeam,
        successful_cli_output,
    },
};

const LIST: &[&str] = &["pane", "list"];

pub(crate) async fn check_first_list(lead: &mut Member) -> Result<()> {
    let reply = Signal::begin("first unseated window inventory");
    let output = lead.cli_response(LIST, None).await?;
    if output["status"] == 0 {
        let inventory = successful_cli_output(LIST, &output)?;
        let process_label = format!(" ({})", lead.provider_pid()?);
        if target_rows(&inventory)?.iter().any(|row| {
            row["is_self"] == true
                || row["label"]
                    .as_str()
                    .is_some_and(|label| label.ends_with(&process_label))
        }) {
            reply.seen("the inventory lists the caller's window");
            return Ok(());
        }
        let reason = "the first inventory omitted the caller's window without a pending response";
        reply.product_failed(reason);
        return Err(io::Error::other(reason).into());
    }
    let report = failed_cli_output(LIST, &output)?;
    if explains_pending_window(&report) {
        reply.seen("the caller was told to try the inventory again after window observation");
        return Ok(());
    }
    let reason =
        format!("the first pane list did not explain pending window observation: {report}");
    reply.product_failed(&reason);
    Err(io::Error::other(reason).into())
}

fn explains_pending_window(report: &Value) -> bool {
    (report["code"] == "member_observation_unavailable"
        || report["diagnostic"]["reason"] == "member_observation_unavailable")
        && report["retry_safe"] == true
        && report["next_commands"]
            .as_array()
            .is_some_and(|commands| commands.iter().any(|command| command == "azami pane list"))
}

pub async fn run(binary: &Path, peer: &Path, lead: &Provider, reviewer: &Provider) -> Result<()> {
    let mut world = match AgentMode::selected()? {
        AgentMode::Substitute => World::start(binary, peer).await?,
        AgentMode::Real => World::start_real(binary, peer).await?,
    };
    let outcome = async {
        world.start_worker().await?;
        let mut caller = lead.start(&world, "first-list-caller").await?;
        let reviewer = reviewer.start(&world, "first-list-reviewer").await?;
        check_first_list(&mut caller).await?;

        let verifier = lead.start(&world, "first-list-verifier").await?;
        let mut windows = [caller, reviewer, verifier];
        let team = SeatedTeam::create(&world, &mut windows, "first-inventory").await?;
        team.check_alive(&mut windows, &[], &[], &[], &[]).await?;
        for window in windows {
            window.stop().await?;
        }
        Ok(())
    }
    .await;
    let finish = world.finish().await;
    outcome.and(finish)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::explains_pending_window;

    #[test]
    fn the_pending_answer_names_window_observation_and_the_next_read() {
        let answer = json!({
            "code": "client_member_credential_rejected",
            "diagnostic": {"reason": "member_observation_unavailable"},
            "retry_safe": true,
            "next_commands": ["azami pane list"]
        });
        assert!(explains_pending_window(&answer));

        let mut missing_next_read = answer.clone();
        missing_next_read["next_commands"] = json!(["azami member show"]);
        assert!(!explains_pending_window(&missing_next_read));

        let mut denied = answer;
        denied["code"] = json!("team_actor_required");
        denied["diagnostic"] = Value::Null;
        assert!(!explains_pending_window(&denied));
    }
}
