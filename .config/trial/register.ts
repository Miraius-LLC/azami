import { enrollmentTerminal } from "../enrollment-terminal";

const [binary, origin, config] = Bun.argv.slice(2);
if (!binary || !origin || !config) throw new Error("Expected the trial binary, HTTPS origin, and Server configuration");
const { enroll, close } = enrollmentTerminal(args => [binary, "--lang", "en", ...args]);
async function register() {
  const requester = await enroll(
    ["login", origin, "--with-worker"],
    ["server", "admin", "approve", "--config", config],
  );
  const [, node] = await requester.expect(/Register Worker Node ([A-Za-z0-9:_-]+)\./);
  await requester.complete();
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
