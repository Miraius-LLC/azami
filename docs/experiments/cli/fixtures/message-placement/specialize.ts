// Narrow the PostgreSQL census to Message writes in a disposable checkout.
const [path] = Bun.argv.slice(2);
if (!path) throw Error("Expected the copied census scenario");
let script = await Bun.file(path).text();
function replace(marker: string, replacement: string) {
  if (script.split(marker).length !== 2) throw Error(`Expected one marker: ${marker}`);
  script = script.replace(marker, () => replacement);
}
const first = script.indexOf('            let message = sample(0, "setup-message"');
const last = script.indexOf("            heartbeat.finish().await;");
if (first < 0 || last < first) throw Error("Census scenario layout changed");
script = script.slice(0, first) + `
            for round in 0..=rounds {
                sample(round, "message-write", "lead-pane",
                    &["message", "write", "member", "--member", "reviewer", "--team", run],
                    Some("Census Message.")).await;
            }
` + script.slice(last);
replace("                let mut child = fixture.directory.azami();",
  '                let binary = std::env::var("AZAMI_CENSUS_CLI").unwrap();\n' +
  "                let mut child = fixture.directory.azami_at(std::path::Path::new(&binary));");
replace("                let output = tokio::task::spawn_blocking(move || {",
  "                let start = std::time::Instant::now();\n                let output = tokio::task::spawn_blocking(move || {");
replace("                }).await.unwrap();\n                if measured {",
  "                }).await.unwrap();\n                let elapsed = start.elapsed().as_nanos();\n                if measured {");
replace("                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()", `
                let value = serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap();
                println!("MESSAGE_RESULT {label} {elapsed} {value}");
                value
`.trimEnd());
await Bun.write(path, script);
