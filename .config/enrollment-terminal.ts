// Drive registration through the public terminal prompts. The transcript
// carries the short code and verification phrase and stays in memory.
export function enrollmentTerminal(command: (args: string[], interactive: boolean) => string[]) {
  const active = new Set<ReturnType<typeof Bun.spawn>>();

  function terminal(args: string[]) {
    const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>();
    const writer = writable.getWriter();
    const process = Bun.spawn(command(args, true), {
      terminal: {
        cols: 120, rows: 24,
        data(_terminal, bytes) { void writer.write(new Uint8Array(bytes)); },
      },
    });
    active.add(process);
    void process.exited.then(() => writer.close());
    const reader = readable.getReader();
    const decoder = new TextDecoder();
    let transcript = "";
    async function expect(pattern: RegExp) {
      for (;;) {
        const match = pattern.exec(transcript);
        if (match) {
          transcript = transcript.slice(match.index + match[0].length);
          return match;
        }
        const read = await reader.read();
        if (read.done) {
          const code = transcript.match(/(?:^|\n)\[?([a-z]+(?:_[a-z]+)+)\]?[: \r\n]/)?.[1];
          const tty = transcript.includes("the input device is not a TTY") ? "TTY unavailable" : undefined;
          throw new Error(`Terminal exited before ${args[0]} reached its expected prompt (${code ?? tty ?? await process.exited})`);
        }
        transcript += decoder.decode(read.value, { stream: true });
      }
    }
    return {
      expect,
      input(value: string) { process.terminal!.write(value); },
      async complete() {
        if (await process.exited !== 0) throw new Error(`Terminal command failed: ${args[0]}`);
        process.terminal!.close();
        active.delete(process);
      },
    };
  }

  async function enroll(request: string[], approval: string[]) {
    const requester = terminal(request);
    const [, code] = await requester.expect(/Approval code ([A-Z0-9]{5}-[A-Z0-9]{5})/);
    const [, phrase] = await requester.expect(/Verification phrase ([A-Z0-9]{5}-[A-Z0-9]{5})/);
    const approver = terminal(approval);
    await approver.expect(/Approval code:/);
    approver.input(code + "\n");
    await approver.expect(/requester's live screen and enter it here:/);
    approver.input(phrase + "\n");
    await approver.expect(/Approve these changes\? \[y\/N\]/);
    approver.input("y\n");
    await approver.expect(/Approved\. The requester can finish registration\./);
    await approver.complete();
    await requester.expect(/Registration is ready on /);
    return requester;
  }

  return {
    enroll,
    terminal,
    close() {
      for (const process of active) { process.kill(); process.terminal?.close(); }
    },
  };
}
