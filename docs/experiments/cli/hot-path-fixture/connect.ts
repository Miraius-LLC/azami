// Separate no-payload connect control, independent of the Azami client.
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

const scratch = mkdtempSync(join(tmpdir(), "hot-path-tls-"));
const ca = join(scratch, "cert.pem");
const key = join(scratch, "key.pem");
let plain: Bun.Server<undefined> | undefined;
let tls: Bun.Server<undefined> | undefined;
try {
  const certificate = Bun.spawnSync([
    "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
    "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
    "-keyout", key, "-out", ca,
  ]);
  if (certificate.exitCode !== 0) throw Error("Could not create disposable certificate");
  const options = { hostname: "127.0.0.1", port: 0, fetch: () => new Response("fixture") };
  plain = Bun.serve(options);
  tls = Bun.serve({ ...options, tls: { cert: readFileSync(ca), key: readFileSync(key) } });
  console.log("pair,arm,status,tcp_to_connect_s,tls_ready_s,first_byte_s,total_s");
  for (let pair = 0; pair <= 10; pair++) {
    for (const arm of pair % 2 ? ["https", "http"] : ["http", "https"]) {
      const server = arm === "https" ? tls : plain;
      const output = await new Response(Bun.spawn([
        "/usr/bin/curl", "-q", "--noproxy", "*", "--http1.1", "--silent", "--show-error",
        "--max-time", "2", "--cacert", ca,
        "--write-out", "\n%{response_code},%{time_connect},%{time_appconnect},%{time_starttransfer},%{time_total}\n",
        `${arm}://127.0.0.1:${server.port}/`,
      ], { stdout: "pipe", stderr: "inherit" }).stdout).text();
      const [body, timings] = output.trim().split("\n");
      if (body !== "fixture" || !timings?.startsWith("200,")) {
        console.log(`${pair},${arm},invalid`);
        throw Error("Invalid connect control response");
      }
      console.log(`${pair},${arm},${timings}`);
    }
  }
} finally {
  await plain?.stop(true);
  await tls?.stop(true);
  rmSync(scratch, { recursive: true, force: true });
}
