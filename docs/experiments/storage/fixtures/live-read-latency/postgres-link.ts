import { connect, createServer, type Socket } from "node:net";

const port = Number(process.argv[2]);
const delay = Number(process.argv[3]);
if (!(port > 0 && port < 65536 && [0, 2, 15, 40].includes(delay))) throw Error("Invalid fixture port or delay");
function forward(source: Socket, target: Socket) {
  source.on("data", (chunk) => {
    if (!delay) target.write(chunk);
    else setTimeout(() => { if (!target.destroyed) target.write(chunk); }, delay / 2);
  });
  source.on("end", () => {
    if (!delay) target.end();
    else setTimeout(() => target.end(), delay / 2);
  });
  source.on("error", () => target.destroy());
  source.on("close", () => {
    if (!source.readableEnded) target.destroy();
  });
}

const listener = createServer({ allowHalfOpen: true }, incoming => {
  const database = connect({ host: "127.0.0.1", port, allowHalfOpen: true });
  incoming.setNoDelay(true);
  database.setNoDelay(true);
  forward(incoming, database);
  forward(database, incoming);
});
listener.listen(0, "127.0.0.1", () => {
  const address = listener.address();
  if (address && typeof address !== "string") console.log(address.port);
});
