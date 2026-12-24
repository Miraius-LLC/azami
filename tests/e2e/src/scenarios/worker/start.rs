//! Check that a window launched before the Worker can receive input once seated.

use std::io;

use serde_json::Value;

use crate::{
    Result, World,
    providers::Provider,
    world::{
        departure::{ready_seating_target, target_rows},
        formation::{SeatedTeam, starts_team},
        successful_cli_output,
    },
};

pub async fn after_window(
    world: &mut World,
    coordinator: &Provider,
    receiver: &Provider,
) -> Result<()> {
    let early = receiver.start(world, "before-worker").await?;
    world.start_worker().await?;

    let mut windows = [
        coordinator.start(world, "coordinator").await?,
        early,
        coordinator.start(world, "verifier").await?,
    ];
    let [lead, reviewer, verifier] = &mut windows;
    ready_seating_target(world, lead).await?;
    let verifier_target = ready_seating_target(world, verifier).await?;
    let team = starts_team(lead, "window-before-worker").await?;
    let reviewer_target = match reviewer.external_label() {
        Some(label) => label.to_owned(),
        None => ready_seating_target(world, reviewer).await?,
    };
    let reviewer_entry = format!("reviewer@{reviewer_target}");
    let verifier_entry = format!("verifier@{verifier_target}");
    let args = [
        "member",
        "add",
        "--team",
        &team,
        "--new-role",
        &reviewer_entry,
        "--new-role",
        &verifier_entry,
    ];
    let inventory = lead.invoke(&["pane", "list"], None).await?;
    let advertised = target_rows(&inventory)?.iter().any(|row| {
        (row["target_id"] == reviewer_target || row["label"] == reviewer_target)
            && row["seating"]["status"]
                .as_str()
                .is_none_or(|status| status == "ready")
    });
    println!("The window opened before the Worker was advertised ready: {advertised}");
    let response = lead.cli_response(&args, None).await?;
    if response["status"] != 0 {
        let refusal: Value = serde_json::from_str(response["stderr"].as_str().unwrap_or_default())?;
        let explains_refusal = matches!(
            refusal["code"].as_str(),
            Some("target_session_ineligible" | "seat_identity_pending")
        ) && refusal["message"]
            .as_str()
            .is_some_and(|message| !message.trim().is_empty())
            && refusal["next_commands"].as_array().is_some_and(|commands| {
                commands
                    .iter()
                    .any(|command| command.as_str().is_some_and(|next| !next.trim().is_empty()))
            });
        if !advertised && explains_refusal {
            println!("PASS early window withheld from readiness with recovery guidance: {refusal}");
            return Ok(());
        }
        return Err(io::Error::other(format!(
            "Early window was not seated with a ready target or explained refusal: advertised={advertised}, {refusal}"
        )).into());
    }

    let added = successful_cli_output(&args, &response)?;
    let seated = SeatedTeam::from_additions(team, &added)?;
    println!("The window opened before the Worker was seated");
    seated.check_alive(&mut windows, &[], &[], &[], &[]).await
}
