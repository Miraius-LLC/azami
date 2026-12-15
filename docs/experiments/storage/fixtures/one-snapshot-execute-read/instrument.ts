import { appendFileSync, readFileSync, writeFileSync } from "node:fs";

const smoke = "apps/azami/tests/cli_smoke.rs";
const source = readFileSync(smoke, "utf8");
const seed = "            drop(storage);\n            let mut beats";
const cases = "                for (key, pane, args, body, clean_worker) in cases {";
const close = '                exec!(round, "task-close",';
for (const marker of [seed, cases, close]) {
  if (source.split(marker).length !== 2) throw Error(`Missing unique census marker: ${marker}`);
}
writeFileSync(smoke, source
  .replace(seed, `            if std::env::var_os("AZAMI_PROFILE_HISTORY").is_some() {
                storage.profile_team_history(&azami_formation::RunId(run.into())).await.unwrap();
                heartbeat.finish().await;
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
` + seed)
  .replace(cases, `                cases.push(("member-show-scoped", "lead-pane", vec!["member", "show", "--team", run], None, false));
                cases.retain(|(key, ..)| matches!(*key,
                    "team-show" | "task-list" | "task-read" | "task-wait" | "member-show" | "member-show-scoped" | "version"));
` + cases)
  .replace(source.slice(source.indexOf(close), source.indexOf("            for thread in subscribers")),
    "            }\n"));
appendFileSync("packages/storage/src/ledger.rs",
  "\n" + readFileSync(new URL("./profile.rs", import.meta.url), "utf8"));
