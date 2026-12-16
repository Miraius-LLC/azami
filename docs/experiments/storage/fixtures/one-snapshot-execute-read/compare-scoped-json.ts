import { createHash } from "node:crypto";

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

function readOutput(source: string, command: "task" | "team"): string {
  const prefix = `SCOPED_JSON ${command} `;
  const matches = source.split("\n").filter((line) => line.startsWith(prefix));
  if (matches.length !== 1) throw Error(`Expected one ${command} JSON response`);
  return matches[0].slice(prefix.length);
}

function canonicalStatus(json: Json): Json {
  const nodes = new Map<string, string>();
  function normalize(value: Json, key: string): Json {
    if (typeof value === "string" && key === "node_id") {
      if (!/^[0-9a-f]{64}$/u.test(value)) throw Error("Unexpected synthetic Node ID");
      if (!nodes.has(value)) nodes.set(value, `fixture-node-${nodes.size + 1}`);
      return nodes.get(value)!;
    }
    if (Array.isArray(value)) return value.map((item) => normalize(item, key));
    if (typeof value === "string" && key === "next_commands") {
      return value.replace(/^AZAMI_SERVER_URL='http:\/\/127\.0\.0\.1:\d+\/'/u, "AZAMI_SERVER_URL='fixture-origin'");
    }
    if (value !== null && typeof value === "object") {
      return Object.fromEntries(Object.entries(value).sort(([a], [b]) => a.localeCompare(b))
        .map(([child, item]) => [child,
          key === "observation" && (child === "received_at" || child === "age_ms") && item !== null
            ? `fixture-${typeof item}`
            : normalize(item, child)]));
    }
    return value;
  }
  return normalize(json, "");
}

const [before, after] = await Promise.all(Bun.argv.slice(2).map((path) => Bun.file(path).text()));
for (const group of ["task", "team"] as const) {
  const compare = (input: string) => {
    const output = readOutput(input, group);
    return group === "task" ? output : JSON.stringify(canonicalStatus(JSON.parse(output)));
  };
  const baseline = compare(before);
  const candidate = compare(after);
  if (baseline !== candidate) throw Error(`Response changed for ${group}`);
  const checksum = createHash("sha256").update(baseline).digest("hex");
  console.log(`${group === "task" ? "task list verbatim" : "team show normalized"} ${checksum}`);
}
