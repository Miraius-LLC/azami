const [path] = Bun.argv.slice(2);
let source = await Bun.file(path).text();
function replace(from: string, to: string) {
  if (source.split(from).length !== 2) throw Error(`Missing or duplicate marker: ${from}`);
  source = source.replace(from, () => to);
}
const begin = source.indexOf('            let message = sample(0, "setup-message"');
const end = source.indexOf("            heartbeat.finish().await;");
if (begin < 0 || end < begin) throw Error("Missing census scenario");
source = source.slice(0, begin) + `
            let message = sample(0, "setup-message", "lead-pane",
                &["message", "write", "member", "id=reviewer", "--team", run], Some("Census Message.")).await;
            let message = message["result"]["message_id"].as_str().unwrap();
            sample(0, "setup-task", "lead-pane",
                &["task", "create", "reviewer", "--team", run, "--summary", "Census Task.",
                  "--acceptance", "Send Result.", "--command-id", "census-fixed"], None).await;
            let task = "task:census-fixed";
            sample(0, "setup-report", "review-pane",
                &["task", "write", task, "--team", run, "--kind", "result", "--command-id", "census-report"],
                Some("Census Result.")).await;
            for round in 0..=rounds {
                let mut cases = [
                    ("task-list", "review-pane", vec!["task", "list", "--team", run]),
                    ("task-read", "lead-pane", vec!["task", "read", task, "--team", run]),
                    ("task-wait", "lead-pane", vec!["task", "wait", task, "--team", run, "--timeout", "10"]),
                    ("message-read", "review-pane", vec!["message", "read", message, "--team", run]),
                    ("message-list", "lead-pane", vec!["message", "list", "--team", run]),
                    ("member-show", "lead-pane", vec!["member", "show"]),
                    ("member-list", "lead-pane", vec!["member", "list", run]),
                    ("pane-list", "lead-pane", vec!["pane", "list"]),
                    ("team-show", "lead-pane", vec!["team", "show", run]),
                ];
                if round % 2 != 0 { cases.reverse(); }
                for (case, pane, args) in cases {
                    sample(round, case, pane, &args, None).await;
                }
            }
` + source.slice(end);
replace("                let mut child = fixture.directory.azami();",
  '                let binary = std::env::var("AZAMI_CENSUS_CLI").unwrap();\n' +
  "                let mut child = fixture.directory.azami_at(std::path::Path::new(&binary));");
replace("                let output = tokio::task::spawn_blocking(move || {",
  "                let start = std::time::Instant::now();\n                let output = tokio::task::spawn_blocking(move || {");
replace("                }).await.unwrap();\n                if measured {",
  "                }).await.unwrap();\n                let elapsed = start.elapsed().as_nanos();\n                if measured {");
replace("                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()",
  '                let value = serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap();\n' +
  '                if measured { println!("READ_SAMPLE {label} {elapsed} {value}"); }\n' +
  '                value');
await Bun.write(path, source);
