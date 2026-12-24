// Bound the difference between the database VM and the fixture host.
const [url, output] = Bun.argv.slice(2);
if (!url || !output || !/^postgres:\/\/[^/]+@127\.0\.0\.1:/.test(url)) {
  throw new Error("Usage: bun db-clock.ts LOOPBACK_DATABASE_URL OUTPUT");
}
const query = "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint;\n";
const child = Bun.spawn([process.env.PSQL ?? "psql", "-XqAt", "-v", "ON_ERROR_STOP=1", url],
  {stdin: "pipe", stdout: "pipe", stderr: "ignore"});
const reader = child.stdout.getReader();
const decoder = new TextDecoder();
let pending = "";
async function row() {
  while (!pending.includes("\n")) {
    const chunk = await reader.read();
    if (chunk.done) throw new Error("Database closed before answering");
    pending += decoder.decode(chunk.value, {stream: true});
  }
  const newline = pending.indexOf("\n");
  const value = Number(pending.slice(0, newline));
  pending = pending.slice(newline + 1);
  if (!Number.isSafeInteger(value) || value <= 0) throw new Error("Invalid database timestamp");
  return value;
}
const rows = ["index\trtt_ns\tclock_lower_ms\tclock_upper_ms"];
for (let i = 0; i < 22; i++) {
  const start = Date.now();
  const before = Bun.nanoseconds();
  child.stdin.write(query);
  await child.stdin.flush();
  const remote = await row();
  const end = Date.now();
  rows.push([i, Bun.nanoseconds() - before, remote - end - 1, remote - start + 1].join("\t"));
}
await child.stdin.end();
if (await child.exited !== 0) throw new Error("Clock probe failed");
await Bun.write(output, rows.join("\n") + "\n");
