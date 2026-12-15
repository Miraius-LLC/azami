import { readFileSync, writeFileSync } from "node:fs";

function update(path: string, before: string, after: string) {
  const original = readFileSync(path, "utf8");
  if (original.split(before).length !== 2) throw Error("Missing unique marker in " + path + ": " + before);
  writeFileSync(path, original.replace(before, () => after));
}

const server = "apps/server/src/workers/formation_entry.rs";
const smoke = "apps/azami/tests/cli_smoke.rs";
const readerBoundary = "                .filter(|reader| looks_like_formation_proof(reader))\n                .ok_or_else(|| EntryError::Rejected.rpc_error())?;";
update(server, readerBoundary, [
  readerBoundary,
  '            if let WireCommand::ReadWaitBatch(batch) = &command',
  '                && batch.visits.iter().any(|visit| visit.task_id.starts_with("task:watch-target-"))',
  '            {',
  '                static READERS: std::sync::Mutex<Option<std::collections::HashSet<String>>> =',
  '                    std::sync::Mutex::new(None);',
  '                if READERS.lock().unwrap().get_or_insert_with(Default::default).insert(reader.to_string()) {',
  '                    tracing::trace!(target: "hot_wait_probe", boundary = "reader");',
  '                }',
  '            }',
].join("\n"));
if (process.argv.includes("--candidate")) {
  const marker = "        let mut commits = self.connections.subscribe_reports(&request.team_id);";
  update(server, marker, [
    marker,
    '        let boundary = format!("holds:{}", 64 - self.connections.report_wait_slots.available_permits());',
    '        tracing::trace!(target: "hot_wait_probe", boundary = boundary.as_str());',
  ].join("\n"));
}
update(smoke, 'cohort.starts_with("idle-")',
  '["idle-", "capacity-", "drain-"].iter().any(|mode| cohort.starts_with(mode))');
const marker = '                let waiter = invoke_seated("lead-pane", &wait);';
update(smoke, marker, readFileSync(new URL("./concurrent.rs", import.meta.url), "utf8") + marker);
