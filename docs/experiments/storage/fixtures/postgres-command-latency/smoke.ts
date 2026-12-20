// Tiny TLS and relay smoke. The command-latency experiment uses the SQLx driver.
import type { Socket } from "bun";

type State = { peer?: Socket<State>; queued: Uint8Array[]; closed?: boolean };

const dbPort = Number(process.env.AZAMI_LATENCY_SMOKE_PORT);
const ca = process.env.AZAMI_LATENCY_SMOKE_CA;
const psql = process.env.AZAMI_LATENCY_SMOKE_PSQL;
if (!Number.isInteger(dbPort) || dbPort < 1024 || dbPort > 65535 || !ca || !psql) {
  throw new Error("Supply the disposable PostgreSQL port, fixture CA, and psql path");
}

const delayMs = 20;
const counts = { connects: 0, clientChunks: 0, serverChunks: 0 };
let relayError: Error | undefined;

function forward(socket: Socket<State>, bytes: Uint8Array, side: "clientChunks" | "serverChunks") {
  const copy = Uint8Array.from(bytes);
  setTimeout(() => {
    // psql closes as soon as it sends Terminate. Queries must have returned
    // before that close. This smoke does not emulate TCP half-close.
    if (socket.data.closed || socket.data.peer?.data.closed) return;
    const peer = socket.data.peer;
    if (!peer) {
      socket.data.queued.push(copy);
    } else if (peer.write(copy) !== copy.length) {
      relayError = new Error("Smoke proxy hit backpressure");
      socket.end();
    }
    counts[side]++;
  }, delayMs);
}

function close(socket: Socket<State>) {
  socket.data.closed = true;
  socket.data.peer?.end();
}

const relay = Bun.listen<State>({
  hostname: "127.0.0.1",
  port: 0,
  socket: {
    open(client) {
      client.data = { queued: [] };
      Bun.connect<State>({
        hostname: "127.0.0.1",
        port: dbPort,
        socket: {
          open(server) {
            counts.connects++;
            server.data = { peer: client, queued: [] };
            client.data.peer = server;
            if (client.data.closed) {
              server.end();
              return;
            }
            for (const bytes of client.data.queued) {
              if (server.write(bytes) !== bytes.length) {
                relayError = new Error("Smoke proxy hit backpressure");
                client.end();
                break;
              }
            }
            client.data.queued.length = 0;
          },
          data: (server, bytes) => forward(server, bytes, "serverChunks"),
          close,
        },
      }).catch((error: Error) => {
        relayError = error;
        client.end();
      });
    },
    data: (client, bytes) => forward(client, bytes, "clientChunks"),
    close,
  },
});

const query = "SELECT pg_backend_pid(), ssl, 1 FROM pg_stat_ssl WHERE pid = pg_backend_pid()";
async function connect(port: number, statements: number) {
  const child = Bun.spawn(
    [
      psql!, "-XAt", "--no-password", "-v", "ON_ERROR_STOP=1",
      ...Array.from({ length: statements }, () => ["-c", query]).flat(),
    ],
    {
      env: {
        PGHOST: "127.0.0.1", PGPORT: String(port), PGDATABASE: "postgres",
        PGUSER: "azami_fixture", PGSSLMODE: "verify-full", PGSSLROOTCERT: ca!,
        PGGSSENCMODE: "disable", PGCONNECT_TIMEOUT: "3",
      },
      stdout: "pipe", stderr: "inherit",
    },
  );
  const timer = setTimeout(() => child.kill(), 5000);
  try {
    const [output, exit] = await Promise.all([new Response(child.stdout).text(), child.exited]);
    const lines = output.trim().split("\n");
    if (exit || lines.length !== statements || lines.some((line) => !/^\d+\|t\|1$/.test(line))) {
      throw new Error("Smoke query failed or the PostgreSQL connection did not use TLS");
    }
    return lines;
  } finally {
    clearTimeout(timer);
  }
}

try {
  for (const [label, port] of [["direct", dbPort], ["delayed", relay.port]] as const) {
    const [first, reused] = await connect(port, 2);
    const [reopened] = await connect(port, 1);
    if (first !== reused || first === reopened || relayError) {
      throw relayError ?? new Error("Expected one reused and one fresh PostgreSQL connection");
    }
    console.log(`${label}: 3 statements, 2 verified TLS connections, backend reuse and reopen observed`);
  }
  if (counts.connects !== 2 || !counts.clientChunks || !counts.serverChunks) {
    throw new Error("Expected both delayed connections to pass through the relay");
  }
  console.log("delayed: both directions used the 20 ms relay timers");
} finally {
  relay.stop(true);
}
