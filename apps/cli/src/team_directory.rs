//! Active Team directory.
use crate::Failure;
use clap::Args;
use serde::Serialize;
use std::io::Write;

#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(long, value_parser = crate::parse_node_id)]
    pub node: Option<String>,
    #[arg(long, default_value = "", hide_default_value = true)]
    pub page_token: String,
}

pub fn render(
    result: azami_client::ListActiveTeamsResponse,
    mut output: impl Write,
    json: bool,
    actor: serde_json::Value,
) -> Result<(), Failure> {
    if json {
        #[derive(Serialize)]
        struct Row<'a> {
            team_id: &'a str,
            team_name: Option<&'a str>,
            formation_display_name: Option<&'a str>,
            coordinator_node_name: Option<&'a str>,
            coordinator_node_id: Option<&'a str>,
        }
        let rows: Vec<_> = result
            .teams
            .iter()
            .map(|team| Row {
                team_id: &team.team_id,
                team_name: team.team_name.as_deref(),
                formation_display_name: None,
                coordinator_node_name: team.coordinator_node_name.as_deref(),
                coordinator_node_id: team.coordinator_node_id.as_deref(),
            })
            .collect();
        return crate::write_json(
            output,
            &serde_json::json!({
                "result": {"teams": rows, "next_page_token": result.next_page_token},
                "actor": actor
            }),
        )
        .map_err(Failure::OutputFailed);
    }
    writeln!(
        output,
        "Authority: {}",
        actor["mode"].as_str().unwrap_or("member")
    )
    .map_err(Failure::OutputFailed)?;
    if let Some(contexts) = actor["contexts"].as_array() {
        for context in contexts {
            let id = context["team_id"].as_str().unwrap_or_default();
            let team = azami_formation::ShortReference::from_team_id(id)
                .map_or_else(|| id.to_owned(), |reference| reference.to_string());
            writeln!(
                output,
                "Team: {} | Member: {}",
                team.escape_debug(),
                crate::formation::member_display_id(
                    context["member_id"].as_str().unwrap_or_default()
                )
                .escape_debug()
            )
            .map_err(Failure::OutputFailed)?;
        }
    }
    writeln!(output, "team_id\tcoordinator_node_id\tteam_name").map_err(Failure::OutputFailed)?;
    for team in result.teams {
        writeln!(
            output,
            "{}\t{}\t{}",
            azami_formation::ShortReference::from_team_id(&team.team_id)
                .map_or_else(|| team.team_id.clone(), |reference| reference.to_string())
                .escape_debug(),
            team.coordinator_node_id.unwrap_or_default().escape_debug(),
            team.team_name.unwrap_or_default().escape_debug()
        )
        .map_err(Failure::OutputFailed)?;
    }
    if !result.next_page_token.is_empty() {
        writeln!(
            output,
            "next_page_token: {}",
            result.next_page_token.escape_debug()
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

impl ListArgs {
    pub fn request(&self) -> azami_client::ListActiveTeamsRequest {
        azami_client::ListActiveTeamsRequest {
            machine_id: self.node.clone(),
            page_token: self.page_token.clone(),
            ..Default::default()
        }
    }

    pub fn first_page_command(&self) -> String {
        let mut command = "azami team list".to_owned();
        if let Some(node) = &self.node {
            command.push_str(" --node=");
            command.push_str(&crate::quote_command_word(node));
        }
        command
    }
}

#[cfg(test)]
#[test]
fn team_directory_recovery_preserves_filters_and_authority() {
    let failure = Failure::TeamDirectoryCursor {
        restart: ListArgs {
            node: Some("node:0123456789abcdef0123456789abcdef".into()),
            page_token: "private-token".into(),
        }
        .first_page_command(),
    };
    let report = failure.report();
    assert_eq!(report.code, "invalid_team_directory_cursor");
    assert_eq!(
        report.next_commands,
        ["azami team list --node='node:0123456789abcdef0123456789abcdef'"]
    );
    assert!(report.message.contains("--page-token"));
    assert!(!report.message.contains("private-token"));
}

#[cfg(test)]
#[test]
fn team_directory_names_only_change_json() {
    let page = azami_client::ListActiveTeamsResponse {
        teams: vec![azami_client::ActiveTeam {
            team_id: "fixture-team".into(),
            team_name: Some("fixture".into()),
            coordinator_node_id: Some("fixture-node".into()),
            coordinator_node_name: Some("Fixture workstation".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let actor = serde_json::json!({"mode": "member"});
    let mut text = Vec::new();
    render(page.clone(), &mut text, false, actor.clone()).unwrap();
    assert_eq!(
        std::str::from_utf8(&text).unwrap(),
        "Authority: member\nteam_id\tcoordinator_node_id\tteam_name\nfixture-team\tfixture-node\tfixture\n"
    );

    let mut json = Vec::new();
    render(page, &mut json, true, actor).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(
        value["result"]["teams"][0]["coordinator_node_name"],
        "Fixture workstation"
    );
}
