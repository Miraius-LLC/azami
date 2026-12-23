// Apply only in the disposable checkout used to build the test service.
const service = Bun.file("apps/azami/src/worker_service.rs");
let source = await service.text();
for (const [before, after] of [
  ['const LABEL: &str = "org.azami.worker";',
   'const LABEL: &str = "org.azami.test.cli-cutover-latency";'],
  ['        // A private temporary file prevents',
   '        let timing = std::time::Instant::now();\n        // A private temporary file prevents'],
  ['        Ok((status.success(), status.code().unwrap_or(-1), text))',
   `        if std::env::var_os("AZAMI_RESTART_PHASES").is_some() {
            eprintln!("restart_phase\\t{}\\t{}\\t{}", args[0], status.code().unwrap_or(-1), timing.elapsed().as_nanos());
        }
        Ok((status.success(), status.code().unwrap_or(-1), text))`],
]) {
  if (source.split(before).length !== 2) throw new Error("Expected one service marker");
  source = source.replace(before, after);
}
await Bun.write(service, source);
