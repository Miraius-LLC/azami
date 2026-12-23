#!/bin/sh
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
cli=apps/azami/src/main.rs
client=packages/client/src/lib.rs
grep -q 'fn main() -> ExitCode' "$cli"
grep -q 'struct OriginTransport' "$client"
awk '
  /^fn main\(\) -> ExitCode \{$/ {
      print "struct WaitProbeObservation(Option<std::time::Instant>);"
      print "impl Drop for WaitProbeObservation {"
      print "    fn drop(&mut self) {"
      print "        if let Some(start) = self.0 {"
      print "            eprintln!(\"WAIT_PHASE observation {}\", start.elapsed().as_nanos());"
      print "        }"
      print "    }"
      print "}"
      print "fn wait_probe_mark(label: &str) {"
      print "    if std::env::var_os(\"AZAMI_WAIT_PHASE_PROBE\").is_some() {"
      print "        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();"
      print "        eprintln!(\"WAIT_PHASE mark {label} {ns}\");"
      print "    }"
      print "}"
      print
      print "    wait_probe_mark(\"cli_main\");"
      next
  }
  /let wait = if let Command::Task\(TaskCommand::Wait\(args\)\) = &mut command/ {
      print "    wait_probe_mark(\"prepare_begin\");"
  }
  /^async fn observe_member_connection\(/ { observing=1 }
  observing && /^\) -> Result<.*MemberConnectionBinding\), Failure> \{$/ {
      print
      print "    let _observation = WaitProbeObservation(std::env::var_os(\"AZAMI_WAIT_PHASE_PROBE\").map(|_| std::time::Instant::now()));"
      observing=0
      next
  }
  /        Some\(TaskWaitPreparation \{/ {
      print "        wait_probe_mark(\"prepare_end\");"
  }
  /    let matched = run_task_wait_batches\(/ {
      print "    wait_probe_mark(\"result_scan_begin\");"
      in_wait=1
  }
  in_wait && /^    let request = azami_client::ListAssignmentReportsRequest \{/ {
      print "    wait_probe_mark(\"result_found\");"
  }
  /    state.accept_match\(&matched\);/ {
      print "    wait_probe_mark(\"body_found\");"
      in_wait=0
  }
  /        if !valid_wait_batch\(&request, &batch\) \{/ {
      print "        if std::env::var_os(\"AZAMI_WAIT_PHASE_PROBE\").is_some() {"
      print "            eprintln!(\"WAIT_PHASE batch {} {}\", request.hold_ms, u8::from(batch.held));"
      print "        }"
  }
  /                        tokio::time::sleep\(delay\).await;/ {
      print "                        wait_probe_mark(\"idle_begin\");"
      print
      print "                        wait_probe_mark(\"idle_end\");"
      next
  }
  {print}
' "$cli" > "$cli.baseline"
mv "$cli.baseline" "$cli"

awk -v overlay="$here/wait-probe-connector.rs" '
  /^struct OriginTransport \{/ {
      print
      getline
      sub("HttpsConnector<HttpConnector>", "WaitProbeConnector<HttpsConnector<HttpConnector>>")
      print
      next
  }
  /http: builder.build\(connector\),/ { sub("build\\(connector\\)", "build(WaitProbeConnector(connector))") }
  /        let pending_response = self.http.request\(request\);/ {
      print "        let wait_probe = std::env::var_os(\"AZAMI_WAIT_PHASE_PROBE\").map(|_| ("
      print "            request.uri().path().rsplit(\x27/\x27).next().unwrap_or(\"unknown\").to_owned(),"
      print "            wait_probe_epoch_ns(),"
      print "        ));"
  }
  /ObservedBody \{ body, observation \}/ { sub("body, observation", "body, observation, wait_probe") }
  /^struct ObservedBody \{$/ {
      while ((getline row < overlay) > 0) print row
      close(overlay)
      print
      print "    wait_probe: Option<(String, u128)>,"
      next
  }
  {print}
' "$client" > "$client.baseline"
mv "$client.baseline" "$client"
awk '/^tokio = .*"sync"/{print;print "tower-service = \"0.3\"";next}{print}' \
    packages/client/Cargo.toml > packages/client/Cargo.toml.baseline
mv packages/client/Cargo.toml.baseline packages/client/Cargo.toml
awk '
    /^name = "azami-client"$/ { inside=1 }
    inside && /^ "tokio",$/ { print; print " \"tower-service\","; next }
    /^\[\[package\]\]$/ { inside=0 }
    {print}
' Cargo.lock > Cargo.lock.baseline
mv Cargo.lock.baseline Cargo.lock
