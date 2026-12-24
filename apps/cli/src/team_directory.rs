//! Active Team directory.
use crate::Failure;
use clap::Args;
use serde::Serialize;
use std::io::Write;

#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(long, value_parser = crate::parse_node_id)]
    pub node: Option<String>,
    #[arg(long)]
    pub operator: bool,
    /// Teams per page (1–100, default 50).
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub page_size: u32,
    #[arg(long, default_value = "", hide_default_value = true)]
    pub page_token: String,
}

pub async fn write(
    client: &azami_client::Client,
    args: ListArgs,
    output: impl Write,
    json: bool,
    actor: serde_json::Value,
) -> Result<(), Failure> {
    let restart = args.first_page_command();
    let result = client
        .list_active_teams(args.request())
        .await
        .map_err(|error| {
            if error.code() == "invalid_team_directory_cursor" {
                Failure::TeamDirectoryCursor { restart }
            } else {
                Failure::OperatorConnection(error)
            }
        })?;
    render(result, output, json, actor)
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
                coordinator_node_name: None,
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
            page_size: self.page_size,
            page_token: self.page_token.clone(),
            ..Default::default()
        }
    }

    pub fn first_page_command(&self) -> String {
        let mut command = format!("azami team list --page-size={}", self.page_size);
        if let Some(node) = &self.node {
            command.push_str(" --node=");
            command.push_str(&crate::quote_shell_word(node));
        }
        if self.operator {
            command.push_str(" --operator");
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
            operator: true,
            page_size: 3,
            page_token: "private-token".into(),
        }
        .first_page_command(),
    };
    let report = failure.report();
    assert_eq!(report.code, "invalid_team_directory_cursor");
    assert_eq!(
        report.next_commands,
        ["azami team list --page-size=3 --node='node:0123456789abcdef0123456789abcdef' --operator"]
    );
    assert!(report.message.contains("--page-token"));
    assert!(!report.message.contains("private-token"));
}
