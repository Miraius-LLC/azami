#!/bin/sh
set -eu
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
smoke=apps/azami/tests/cli_smoke.rs
test "$(grep -c '^        let run = "run:member-cli";$' "$smoke")" -eq 1
# The alternate executable changes the test harness only.
awk -v overlay="$fixture/fixture-reports.rs" '
  /^                let mut command = fixture.directory.azami\(\);$/ && preceding {
      print "                let mut command = match std::env::var_os(\"AZAMI_LATENCY_CLI\") {"
      print "                    Some(cli) => fixture.directory.azami_at(std::path::Path::new(&cli)),"
      print "                    None => fixture.directory.azami(),"
      print "                };"
      next
  }
  /let invoke_with_format =/ { preceding=1 }
  /^        let invoke = \|pane:/ { preceding=0 }
  { print }
  /^        let run = "run:member-cli";$/ {
      while ((getline row < overlay) > 0) print row
      close(overlay)
  }
' "$smoke" > "$smoke.baseline"
mv "$smoke.baseline" "$smoke"
private_ca=apps/azami/tests/worker_connection/private_ca.rs
grep -q 'let database = format!("sqlite://' "$private_ca"
awk '
   /^    async fn start\(path: &Path, ca: &FixtureCa, expired: bool\) -> Self \{$/ {
       print
       print "        Self::start_with_database(path, ca, expired, None).await"
       print "    }"
       print "    async fn start_with_database(path: &Path, ca: &FixtureCa, expired: bool, database: Option<&str>) -> Self {"
       next
   }
   /let database = format!\("sqlite:/ {
       print "        let database = database.map(str::to_owned).unwrap_or_else(|| format!(\"sqlite://{}?mode=rwc\", path.join(\"ledger.db\").display()));"
       next
   }
   {print}
' "$private_ca" > "$private_ca.baseline"
mv "$private_ca.baseline" "$private_ca"
cat "$fixture/tls-routes.rs" >> apps/azami/tests/worker_connection/code_enrollment_trust.rs
