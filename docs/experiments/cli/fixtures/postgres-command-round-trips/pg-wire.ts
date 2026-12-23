import { writeSync } from "node:fs";
import { createConnection, createServer, type Socket } from "node:net";

const upstream = Number(process.argv[2]);
if (!Number.isInteger(upstream) || upstream < 1) throw Error("Expected isolated PostgreSQL port");
let active = "-";
let connection = 0;

type Pending = {
  sample: string; kind: string; marker: boolean; commands: string[];
  sequence: number; sql: string[];
};

function readFrames(socket: Socket, startup: boolean,
                    accept: (type: string, body: Buffer) => void) {
  let pending = Buffer.alloc(0);
  socket.on("data", (chunk: Buffer) => {
    pending = Buffer.concat([pending, chunk]);
    for (;;) {
      const offset = startup ? 0 : 1;
      if (pending.length < offset + 4) break;
      const length = pending.readUInt32BE(offset);
      if (length < 4 || length > 64 * 1024 * 1024) throw Error("Invalid PostgreSQL frame");
      if (pending.length < offset + length) break;
      const body = pending.subarray(offset + 4, offset + length);
      if (startup) {
        const protocol = body.readUInt32BE(0);
        if ((protocol >>> 16) !== 3 && protocol !== 80877102) {
          throw Error("The disposable PostgreSQL probe requires plaintext protocol v3");
        }
        startup = false;
      } else {
        accept(String.fromCharCode(pending[0]), body);
      }
      pending = pending.subarray(offset + length);
    }
  });
}

const listener = createServer((frontend) => {
  const id = ++connection;
  const backend = createConnection({ host: "127.0.0.1", port: upstream });
  const queue: Pending[] = [];
  let initialReady = true;
  let pid = 0;
  let sequence = 0;
  let bufferedSql: string[] = [];
  const statements = new Map<string, string>();
  const portals = new Map<string, string>();
  readFrames(frontend, true, (kind, body) => {
    if (kind === "P" || kind === "B" || kind === "E") {
      const end = body.indexOf(0);
      const first = body.toString("utf8", 0, end);
      if (kind === "P" || kind === "B") {
        const next = body.toString("utf8", end + 1, body.indexOf(0, end + 1));
        if (kind === "P") statements.set(first, next);
        else portals.set(first, next);
      } else {
        const sql = statements.get(portals.get(first) ?? "");
        if (sql === undefined) throw Error("Execute without a parsed statement");
        bufferedSql.push(sql);
      }
    }
    if (kind !== "Q" && kind !== "S") return;
    const marker = kind === "Q"
      ? /^SELECT 'azami_census_(begin|end)\/([0-9]+\/[a-z-]+)'\0$/.exec(body.toString())
      : null;
    if (marker?.[1] === "begin") {
      if (active !== "-") throw Error(`Overlapping samples: ${active}, ${marker[2]}`);
      active = marker[2];
    } else if (marker?.[1] === "end") {
      if (active !== marker[2]) throw Error(`Unmatched end marker: ${marker[2]}`);
      active = "-";
    }
    const sample = marker ? marker[2] : active;
    if (queue.length > 0 && sample !== "-") console.log(`PIPELINED ${sample} ${id}`);
    const sql = kind === "Q" ? [body.toString().replace(/\0$/, "")] : bufferedSql;
    bufferedSql = [];
    queue.push({ sample, kind, marker: Boolean(marker), commands: [], sequence: ++sequence, sql });
  });
  readFrames(backend, false, (kind, body) => {
    if (kind === "K") pid = body.readUInt32BE(0);
    if (kind === "C" && queue[0]) queue[0].commands.push(body.toString().replace(/\0$/, ""));
    if (kind !== "Z") return;
    if (initialReady) {
      initialReady = false;
      return;
    }
    const request = queue.shift();
    if (!request) throw Error(`Unexpected ReadyForQuery on connection ${id}`);
    const state = String.fromCharCode(body[0]);
    console.log(`PG ${pid}:${request.sequence} ${request.kind} ${state} ${JSON.stringify({ commands: request.commands, sql: request.sql })}`);
    if (request.marker) {
      console.log(`MARK ${request.sample}`);
    } else if (request.sample !== "-") {
      console.log(`CYCLE ${request.sample} ${id} ${request.kind} ${state} ${JSON.stringify(request.commands)}`);
    }
  });
  frontend.on("error", () => backend.destroy());
  backend.on("error", () => frontend.destroy());
  frontend.on("close", () => backend.destroy());
  backend.on("close", () => frontend.destroy());
  frontend.pipe(backend);
  backend.pipe(frontend);
});
listener.listen(0, "127.0.0.1", () => {
  const address = listener.address();
  if (!address || typeof address === "string") throw Error("Missing probe listener");
  writeSync(3, `READY ${address.port}\n`);
});
