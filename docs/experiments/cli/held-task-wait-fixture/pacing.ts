import { readFileSync, writeFileSync } from "node:fs";
function update(path: string, before: string, after: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(before).length !== 2) throw Error(path + ": " + before);
  writeFileSync(path, source.replace(before, () => after));
}
const server="apps/server/src/workers/formation_entry.rs";
update(server, '            tracing::trace!(target: "hot_wait_probe", boundary = "rpc");',
  '            let boundary = format!("rpc:{}", ' +
  (process.argv.includes("--candidate") ? "wait.hold_ms" : "0") +
  ');\n            tracing::trace!(target: "hot_wait_probe", boundary = boundary.as_str());');
update(server, '        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;',
  '        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;\n        if scope.route == Route::TaskWait {\n            tracing::trace!(target: "hot_wait_probe", boundary = "prepare");\n        }');
const smoke="apps/azami/tests/cli_smoke.rs";
update(smoke, 'let count = |name| marks.iter().filter(|(mark, _)| mark == name).count();',
  'let count = |name| marks.iter().filter(|(mark, _)| mark.starts_with(name)).count();\n                    for (mark, at) in &marks { if mark.starts_with("rpc:") || mark == "prepare" {\n                        eprintln!("WATCH_PACING {} {} {}", cohort, at.duration_since(origin).as_millis(), mark);\n                    } }');
