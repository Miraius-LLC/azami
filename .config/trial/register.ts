import { enrollmentTerminal } from "../enrollment-terminal";

const [binary, origin, config, ca] = Bun.argv.slice(2);
if (!binary || !origin || !config || !ca) throw new Error("Expected the trial binary, HTTPS origin, Server configuration, and trust export");
const { enroll, close } = enrollmentTerminal(args => [binary, "--lang", "en", ...args]);
async function register() {
  const requester = await enroll(
    ["node", "add", origin, "--ca", ca, "--executable", `${ca}/unavailable-worker`],
    ["server", "node", "add", "--config", config],
  );
  const [, node] = await requester.expect(/Register Worker Node ([A-Za-z0-9:_-]+)\./);
  // The trial owns a foreground Worker and must not create a login job.
  await requester.expect(/service_(?:manager_unavailable|executable_unavailable|definition_conflict|configuration_invalid)/);
  await requester.complete(5);
  console.log(node);
}

const deadline = setTimeout(() => {
  close();
  process.exitCode = 1;
}, 25_000);
try {
  await register();
} finally {
  clearTimeout(deadline);
  close();
}
