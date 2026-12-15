import { readFileSync, writeFileSync } from "node:fs";

const path = "apps/azami/tests/cli_smoke.rs";
const src = readFileSync(path, "utf8");
const marker = '            let msg = exec!(0, "setup-message",';
if (src.split(marker).length !== 2) throw Error("expected exactly one census probe marker");
writeFileSync(path, src.replace(marker, `            if std::env::var_os("AZAMI_CHECK_SCOPED_JSON").is_some() {
                for (group, verb) in [("task", "list"), ("team", "show")] {
                    let json = exec!(0, "setup-json", vec![group, verb, "--team", run], None).await;
                    assert!(json["result"]["contexts"].is_array(), "{json}");
                    println!("SCOPED_JSON {group} {json}");
                }
                for thread in subscribers { thread.abort(); }
                for beat in beats { beat.finish().await; }
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
` + marker));
