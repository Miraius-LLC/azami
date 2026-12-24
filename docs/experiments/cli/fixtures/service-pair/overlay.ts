const [mode] = Bun.argv.slice(2);
if (mode === "build") {
  const file = Bun.file("apps/azami/src/worker_service.rs");
  let source = await file.text();
  for (const [target, replacement] of [
    ["org.azami.worker", "org.azami.test.service-pair"],
    ["        // A private temporary file prevents", "        let trace = std::time::Instant::now();\n        // A private temporary file prevents"],
    ["        Ok((status.success(), status.code().unwrap_or(-1), text))", '        eprintln!("manager_phase\\t{}\\t{}", args[0], trace.elapsed().as_nanos());\n        Ok((status.success(), status.code().unwrap_or(-1), text))'],
  ]) {
    if (source.split(target).length !== 2) throw Error(target);
    source = source.replace(target, replacement);
  }
  await Bun.write(file, source);
} else if (mode === "probe") {
  const file = Bun.file("apps/azami/tests/cli_smoke.rs");
  const source = await file.text();
  const marker = "        if addition == Addition::CloseRecovery {";
  if (source.split(marker).length !== 2) throw Error(marker);
  const fixture = await Bun.file(import.meta.dir + "/worker.rs.inc").text();
  await Bun.write(file, source.replace(marker, fixture + "\n" + marker));
} else {
  throw Error("Choose build or probe");
}
