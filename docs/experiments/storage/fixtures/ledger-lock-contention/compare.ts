import { readFileSync } from "node:fs";

const root = process.argv[2];
if (!root) throw Error("Usage: bun compare.ts EVIDENCE_DIRECTORY");

const runs = ["baseline-1", "candidate-1", "candidate-2", "baseline-2"];
const budgets = { send: [5, 4], progress: [2, 2], lookup: [4, 2], show: [2, 0] };
const median = (values: number[]) => {
  const sorted = values.toSorted((a, b) => a - b);
  if (sorted.length % 2) return sorted[Math.floor(sorted.length / 2)];
  return (sorted[sorted.length / 2 - 1] + sorted[sorted.length / 2]) / 2;
};
const ms = (ns: number) => +(ns / 1e6).toFixed(3);

function read(run: string, arm: "control" | "measured") {
  const rows = readFileSync(`${root}/${run}/${arm}.tsv`, "utf8").split("\n").map(line => line.split(" "));
  if (!rows.some(([kind, code]) => kind === "EXIT" && code === "0")) throw Error(`${run}/${arm} failed`);
  return rows;
}

const observations = runs.map(run => ({ control: read(run, "control"), measured: read(run, "measured") }));
const digests = new Set(observations.flatMap(({ control, measured }) =>
  [control, measured].map(rows => rows.find(([label, count]) => label === "LOCK_SEED" && count === "10000")?.[2])));
if (digests.size !== 1 || digests.has(undefined)) throw Error("Fixture digest changed");

function cohort(rows: string[][], phase: string, op: string, count: number) {
  const commands = rows.filter(([kind, tag]) => kind === "LOCK_COMMAND" && tag.startsWith(`${phase}:${op}:`));
  if (commands.length !== count || commands.some(([, , code, , verified]) => code !== "0" || verified !== "true")) {
    throw Error(`Incomplete ${phase}/${op} cohort`);
  }
  return commands;
}

let passed = true;
console.log("Operation | Locks per CLI in A1/B1/B2/A2 | Mixed wait medians (ms) | Mixed hold medians (ms) | Serial CLI medians without trace (ms) | Result");
for (const [op, budget] of Object.entries(budgets)) {
  const samples = observations.map(({ control, measured }) => {
    const serial = cohort(control, "serial", op, 2);
    const mixed = cohort(measured, "mixed", op, 16);
    const transactions = mixed.map(([, tag]) => measured.filter(([label, invocation]) =>
      label === "LOCK_SAMPLE" && invocation === tag));
    if (transactions.flat().some(row => row[5] !== "true")) throw Error("Missing transaction acknowledgement");
    return {
      serial: median(serial.map(row => Number(row[3]))),
      counts: new Set(transactions.map(rows => rows.length)),
      wait: median(transactions.map(rows => rows.reduce((sum, row) => sum + Number(row[3]), 0))),
      hold: median(transactions.map(rows => rows.reduce((sum, row) => sum + Number(row[4]), 0))),
    };
  });
  const [a1, b1, b2, a2] = samples;
  const locksPass = samples.every(({ counts }, index) =>
    counts.size === 1 && counts.has(index === 0 || index === 3 ? budget[0] : budget[1]));
  const gain = Math.min(a1.wait, a2.wait) - Math.max(b1.wait, b2.wait);
  const noise = Math.max(Math.abs(a1.wait - a2.wait), Math.abs(b1.wait - b2.wait));
  const waitPass = (op !== "send" && op !== "progress") || gain > noise;
  const serialPass = Math.max(b1.serial, b2.serial) <= Math.max(a1.serial, a2.serial) + Math.abs(a1.serial - a2.serial);
  passed &&= locksPass && waitPass && serialPass;
  console.log(`${op} | ${samples.map(row => [...row.counts].join(",")).join("/")} | ${samples.map(row => ms(row.wait)).join("/")} | ${samples.map(row => ms(row.hold)).join("/")} | ${samples.map(row => ms(row.serial)).join("/")} | locks=${locksPass} wait=${waitPass} serial=${serialPass}`);
}
console.log(`GATES ${passed ? "PASS" : "FAIL"}`);
