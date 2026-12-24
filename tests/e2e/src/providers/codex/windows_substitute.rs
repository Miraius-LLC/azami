//! Scripted Codex App Server for ordinary Windows terminal scenarios.

use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use crate::{Member, Result, World, platform::windows::Terminal, team::Conversation};

pub fn list() {
    println!("@agent\tcodex\tcodex\tAZAMI_TEST_CODEX\tInstall Codex and put it on PATH.\t");
}

pub(crate) fn has_task_input(member: &Member, task: &str, summary: &str) -> Result<bool> {
    let prompt = super::codex_task_prompt(task);
    let summary = member.has_input_line(summary)?;
    let prompt = member.has_input_line(&prompt)?;
    crate::team::one_input(usize::from(summary) + usize::from(prompt))
}

pub const SUBSTITUTE: Provider = Provider;
pub struct Provider;

impl Provider {
    pub async fn start(&self, world: &World, name: &str) -> Result<Member> {
        let root = world.root.join(name);
        fs::create_dir(&root)?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut environment = world.environment.clone();
        for (key, value) in [
            ("E2E_CODEX_DIRECTORY", root.as_os_str()),
            ("E2E_CODEX_THREAD", session.as_ref()),
            ("E2E_AZAMI_EXE", world.binary.as_os_str()),
        ] {
            environment.push((key.into(), value.to_owned()));
        }
        let mut terminal = Terminal::spawn(
            &root,
            &world.binary,
            &["--lang", "en", "agent", "create", "codex"],
            &environment,
            world.deadline,
        )
        .await?;
        terminal
            .until_output("Type a prompt or /exit.", world.deadline)
            .await?;
        println!("PROVIDER scripted App Server started for {name}");
        Ok(Member {
            terminal,
            root,
            session,
            deadline: world.deadline,
        })
    }

    pub(crate) async fn reopen(&self, _: &World, _: &str, _: Terminal) -> Result<Member> {
        Err(io::Error::other(
            "The Windows substitute does not yet support reopening its owning terminal",
        )
        .into())
    }
}

pub async fn run() -> Result<()> {
    let root = PathBuf::from(
        env::var_os("E2E_CODEX_DIRECTORY")
            .ok_or_else(|| io::Error::other("Missing fixture directory"))?,
    );
    let thread = env::var("E2E_CODEX_THREAD")?;
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    let mut count = 0;
    while let Some(line) = input.next_line().await? {
        let request: Value = serde_json::from_str(&line)?;
        let id = &request["id"];
        if id.is_null() {
            continue;
        }
        let method = request["method"].as_str().unwrap_or_default();
        let mut notifications = Vec::new();
        let response = match method {
            "initialize" => json!({}),
            "thread/start" => json!({"thread": {"id": thread}}),
            "mcpServerStatus/list" => {
                json!({"data": [{"name":"azami_member","tools":{"task_list":{}, "task_result":{}}}]})
            }
            "turn/start" | "turn/steer" => {
                count += 1;
                let turn = format!("e2e-turn-{count}");
                let text = request["params"]["input"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|value| value["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let marker = match text
                    .strip_prefix("e2e-cli:")
                    .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
                {
                    Some(id) => {
                        execute_cli(&root, id).await?;
                        format!("E2E_CLI_RESULT_{id}")
                    }
                    None => {
                        let mut transcript = fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(root.join("conversation.jsonl"))?;
                        writeln!(transcript, "{}", serde_json::to_string(&text)?)?;
                        "E2E_INPUT_RECORDED".into()
                    }
                };
                notifications.push(json!({"method":"item/agentMessage/delta","params":{"threadId":thread,"turnId":turn,"delta":marker}}));
                notifications.push(json!({"method":"turn/completed","params":{"threadId":thread,"turn":{"id":turn,"status":"completed"}}}));
                json!({"turn":{"id":turn,"status":"inProgress"}})
            }
            _ => {
                output.write_all(format!("{}\n",json!({"id":id,"error":{"code":-32601,"message":"Unimplemented substitute method"}})).as_bytes()).await?;
                output.flush().await?;
                continue;
            }
        };
        output
            .write_all(format!("{}\n", json!({"id":id,"result":response})).as_bytes())
            .await?;
        for frame in notifications {
            output.write_all(format!("{frame}\n").as_bytes()).await?;
        }
        output.flush().await?;
    }
    Ok(())
}

async fn execute_cli(root: &Path, id: &str) -> Result<()> {
    let program = PathBuf::from(
        env::var_os("E2E_AZAMI_EXE").ok_or_else(|| io::Error::other("Missing staged CLI"))?,
    );
    let request: Value =
        serde_json::from_slice(&fs::read(root.join(format!("{id}.request.json")))?)?;
    let args: Vec<String> = serde_json::from_value(request["args"].clone())?;
    let body: Option<String> = serde_json::from_value(request["body"].clone())?;
    let output = crate::platform::windows::cli_output(&program, args, body).await?;
    fs::write(
        root.join(format!("{id}.response.json")),
        serde_json::to_vec(&json!({
            "status":output.status.code(), "stdout":String::from_utf8(output.stdout)?, "stderr":String::from_utf8(output.stderr)?
        }))?,
    )?;
    Ok(())
}
