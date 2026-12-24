const path = "apps/azami/tests/owned_codex_terminal_round_trip.rs";
let source = await Bun.file(path).text();
function insert(marker: string, text: string) {
  if (source.split(marker).length !== 2) throw new Error("Fixture marker moved: " + marker);
  source = source.replace(marker, text + marker);
}
insert("    reopened_task_list: Mutex<Option<Value>>,", `    survey_message: Mutex<Option<(String, tokio::sync::oneshot::Sender<(Instant, u128)>)>>,
`);
insert("    let holding = user_text.contains(&BUSY_PROMPT);", `    {
        let mut sample = busy.survey_message.lock().unwrap();
        if sample.as_ref().is_some_and(|(body, _)| user_text.iter().any(|text| text.contains(body))) {
            let (_, sender) = sample.take().unwrap();
            let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
            let _ = sender.send((Instant::now(), epoch.as_millis()));
        }
    }
`);
insert("    let database = if std::env::var_os(\"AZAMI_TEST_POSTGRES_ADMIN_URL\").is_some() {\n        Some(azami_storage::PostgresDatabase::create().await.unwrap())\n    } else {\n        None\n    };\n    terminal_round_trip(\n        None,",
  `    if let Ok(database_url) = std::env::var("AZAMI_SURVEY_DELIVERY_DB") {
        terminal_round_trip(None, false, false, Some(&database_url)).await;
        return;
    }
`);
const seated = '    check_seat(&fixture, &mut lead, "lead", "lead", &lead_target).await;\n';
if (source.split(seated).length !== 2) throw new Error("Coordinator seat probe moved");
source = source.replace(seated, seated + await Bun.file(import.meta.dir + "/delivery.rs.inc").text());
await Bun.write(path, source);
