import { connect, createServer } from "node:net";

const port = Number(process.argv[2]);
if (!(port > 0 && port < 65536)) throw Error("Invalid disposable database port");
let bytes = 0;
let rows = 0;
let rowBytes = 0;
let connections = 0;
const counters = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response(`${bytes} ${rows} ${rowBytes} ${connections}\n`),
});

const relay = createServer(incoming => {
  connections++;
  const database = connect({ host: "127.0.0.1", port });
  incoming.setNoDelay(true);
  database.setNoDelay(true);
  const header = Buffer.allocUnsafe(5);
  let used = 0;
  let remaining = 0;
  let fullRow = 0;
  database.on("data", chunk => {
    bytes += chunk.length;
    let offset = 0;
    while (offset < chunk.length) {
      if (remaining) {
        const part = Math.min(remaining, chunk.length - offset);
        offset += part;
        remaining -= part;
        if (!remaining && fullRow) {
          rows++;
          rowBytes += fullRow;
          fullRow = 0;
        }
      } else {
        const part = Math.min(5 - used, chunk.length - offset);
        chunk.copy(header, used, offset, offset + part);
        used += part;
        offset += part;
        if (used !== 5) continue;
        const length = header.readUInt32BE(1);
        if (length < 4) throw Error("Unframed PostgreSQL response; use sslmode=disable");
        used = 0;
        remaining = length - 4;
        if (header[0] === 68 && remaining) fullRow = length + 1;
      }
    }
  });
  incoming.pipe(database);
  database.pipe(incoming);
  incoming.on("error", () => database.destroy());
  database.on("error", () => incoming.destroy());
  incoming.on("close", () => database.destroy());
  database.on("close", () => incoming.destroy());
});

relay.listen(0, "127.0.0.1", () => {
  const address = relay.address();
  if (address && typeof address !== "string") console.log(address.port, counters.port);
});
