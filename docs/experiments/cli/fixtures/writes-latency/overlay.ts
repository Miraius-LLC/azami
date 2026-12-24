const smoke = Bun.file("apps/azami/tests/cli_smoke.rs");
let source = await smoke.text();
const start = source.indexOf("    async fn run_member_report_contract(");
const end = source.indexOf('        if addition == Addition::Messages {\n            let args =', start);
if (start < 0 || end < 0) throw new Error("Member fixture moved");
let fixture = source.slice(start, end);
function replace(before: string, after: string) {
  if (fixture.split(before).length !== 2) throw new Error("Expected one " + before);
  fixture = fixture.replace(before, after);
}
replace(".with_delivery_offers();", `.with_delivery_offers();
        let worker_client = if std::env::var_os("AZAMI_WRITES_ROUNDS").is_some() {
            worker_client.with_direct_delivery()
        } else { worker_client };`);
replace("                    label: Some(name.into()),", `                    label: Some(name.into()),
                    window_id: std::env::var_os("AZAMI_WRITES_ROUNDS").map(|_| format!("{name}-window")),`);
replace("                let mut command = fixture.directory.azami();", `                let mut command = match std::env::var_os("AZAMI_CUTOVER_CLI") {
                    Some(binary) => fixture.directory.azami_at(std::path::Path::new(&binary)),
                    None => fixture.directory.azami(),
                };`);
let node = await Bun.file(import.meta.dir + "/../cli-cutover-coverage/node.rs.inc").text();
const timedSample = await Bun.file(import.meta.dir + "/node-sample.rs.inc").text();
const sampleMarker = "                let (status, elapsed, body, stderr) = output(args).await;";
if (node.split(sampleMarker).length !== 2) throw new Error("Expected one service sample boundary");
node = node.replace(sampleMarker, timedSample.trimEnd());
replace("        if addition == Addition::CloseRecovery {", node.replace("if trace_restart && args == [\"worker\", \"restart\"] {", "if std::env::var_os(\"AZAMI_WRITES_TRACE\").is_some() {").replaceAll(
  "org.azami.test.cli-cutover-latency", "org.azami.test.writes-latency",
) + "\n        if addition == Addition::CloseRecovery {");
const formation = await Bun.file(import.meta.dir + "/formation.rs.inc").text();
replace('        let run = "run:member-cli";', '        let run = "run:member-cli";\n' + formation);
await Bun.write(smoke, source.slice(0, start) + fixture + source.slice(end));
