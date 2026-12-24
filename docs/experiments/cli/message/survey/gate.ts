const [control] = Bun.argv.slice(2);
if (!control) throw new Error("Usage: bun gate.ts CONTROL_SOCKET");
await new Promise<void>((resolve, reject) => {
  let buffer = "";
  // Keep the timing lock until all samples have finished, even if the producer
  // takes longer than expected. The fixture's per-command deadline owns errors.
  Bun.connect({
    unix: control,
    socket: {
      open(socket) { socket.write("measure\n"); },
      data(socket, bytes) {
        buffer += bytes.toString();
        if (buffer === "done\n") socket.end();
      },
      close() {
        if (buffer === "done\n") resolve();
        else reject(new Error("Measurement fixture closed before completion"));
      },
      error(_socket, error) { reject(error); },
    },
  }).catch(reject);
});
