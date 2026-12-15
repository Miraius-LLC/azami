import { readFileSync } from "node:fs";

const dir = process.argv[2];
if (!dir) throw Error("Usage: bun summarize.ts OUTPUT_DIRECTORY");

function read(arm: string) {
  const lines = readFileSync(`${dir}/${arm}.tsv`, "utf8").split("\n").map(line => line.split(" "));
  if (!lines.some(([kind, value]) => kind === "EXIT" && value === "0")) throw Error(`${arm} failed`);
  return lines;
}

function stats(values: number[]) {
  const sorted = values.toSorted((a, b) => a - b);
  if (!sorted.length) return "0 / —";
  const middle = Math.floor(sorted.length / 2);
  const median = sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
  const ms = (ns: number) => (ns / 1e6).toFixed(3);
  return `${sorted.length} / ${ms(median)} / ${ms(sorted[Math.ceil(sorted.length * 0.95) - 1])} / ${ms(sorted.at(-1)!)}`;
}

const measured = read("measured");
const control = read("control");
const locks = measured.filter(([kind, , , , , complete]) => kind === "LOCK_SAMPLE" && complete === "true");
for (const phase of ["serial", "mixed"]) {
  for (const op of ["send", "progress", "lookup", "show"]) {
    const prefix = `${phase}:${op}:`;
    const commands = measured.filter(([kind, tag]) => kind === "LOCK_COMMAND" && tag.startsWith(prefix));
    const comparison = control.filter(([kind, tag]) => kind === "LOCK_COMMAND" && tag.startsWith(prefix));
    const waits: number[] = [];
    const holds: number[] = [];
    const byStage = new Map<string, [number[], number[]]>();
    const lockCounts = new Set<number>();
    for (const [, tag] of commands) {
      const own = locks.filter(([, label]) => label === tag);
      lockCounts.add(own.length);
      const sum = (index: number) => own.reduce((total, row) => total + Number(row[index]), 0);
      waits.push(sum(3));
      holds.push(sum(4));
      let previous = "";
      let occurrence = 1;
      for (const [, , rpc, wait, hold] of own) {
        const name = rpc.split("/").at(-1)!;
        occurrence = previous === name ? occurrence + 1 : 1;
        previous = name;
        const id = `${name}:${occurrence}`;
        const stage = byStage.get(id) ?? [[], []];
        stage[0].push(Number(wait));
        stage[1].push(Number(hold));
        byStage.set(id, stage);
      }
    }
    console.log(phase, op, [...lockCounts].join(","), "|", stats(waits), "|", stats(holds),
      "|", stats(commands.map(row => Number(row[3]))), "|", stats(comparison.map(row => Number(row[3]))));
    if (phase === "mixed") {
      for (const [stage, [wait, hold]] of byStage) console.log(" ", stage, "|", stats(wait), "|", stats(hold));
    }
  }
}
for (const [, , rpc, wait, hold] of locks.filter(([, tag]) => tag === "background")) {
  console.log("background", rpc, "|", stats([Number(wait)]), "|", stats([Number(hold)]));
}
