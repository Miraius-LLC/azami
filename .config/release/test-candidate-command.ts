import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

type Release = {
  tag_name: string;
  prerelease: boolean;
  draft: boolean;
  assets: { name: string; state: string; digest: string }[];
};

export type State = {
  commit: string;
  calls?: string[][];
  release?: Release;
  api_error?: boolean;
  lost_create?: boolean;
  lost_upload?: boolean;
};

const [command, ...args] = process.argv.slice(2);
if (command === "git") {
  assert.deepEqual(args, ["rev-parse", "HEAD"]);
  console.log(process.env.CHECKOUT_SHA);
  process.exit(0);
}
assert.equal(command, "gh");

const fixture = process.env.FIXTURE;
assert(fixture);
const state: State = JSON.parse(readFileSync(fixture, "utf8"));
(state.calls ??= []).push(args);
function fail(): never {
  writeFileSync(fixture!, JSON.stringify(state));
  process.exit(1);
}

if (args[0] === "api") {
  if (state.api_error) fail();
  const endpoint = args.find((arg) => arg.startsWith("repos/"));
  assert(endpoint);
  if (endpoint.includes("/commits/")) {
    console.log(state.commit);
  } else if (endpoint.endsWith("/latest")) {
    console.log(1);
  } else if (endpoint.includes("?per_page")) {
    console.log(JSON.stringify([state.release ? [state.release] : []]));
  } else if (endpoint.includes("/releases/tags/")) {
    console.log(JSON.stringify(state.release));
  } else {
    fail();
  }
} else if (args[0] === "release" && args[1] === "create") {
  assert(
    args.includes("--prerelease") &&
      args.includes("--latest=false") &&
      args.includes("--verify-tag"),
  );
  state.release = { tag_name: args[2], prerelease: true, draft: false, assets: [] };
  if (state.lost_create) {
    state.lost_create = false;
    fail();
  }
} else if (args[0] === "release" && args[1] === "upload") {
  assert(!args.includes("--clobber"));
  assert(state.release);
  const file = args[3];
  const hash = createHash("sha256").update(readFileSync(file)).digest("hex");
  state.release.assets.push({
    name: basename(file),
    state: "uploaded",
    digest: "sha256:" + hash,
  });
  if (state.lost_upload) {
    state.lost_upload = false;
    fail();
  }
} else {
  fail();
}
writeFileSync(fixture, JSON.stringify(state));
