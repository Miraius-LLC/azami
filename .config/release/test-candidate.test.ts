import { afterEach, beforeEach, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { State } from "./test-candidate-command";

const root = join(import.meta.dir, "../..");
const commit = "a".repeat(40);
const otherCommit = "b".repeat(40);
const tag = "v0.0.3-rc.1";
const stableTag = "v0.0.3";
const targets = ["aarch64-apple-darwin", "x86_64-unknown-linux-gnu"];

// Forward slashes let both native tools and the POSIX shell open Windows paths.
function shellPath(path: string): string {
  return process.platform === "win32" ? path.replaceAll("\\", "/") : path;
}

function writeJson(path: string, value: unknown) {
  writeFileSync(path, JSON.stringify(value));
}

class Candidate {
  readonly directory = mkdtempSync(join(tmpdir(), "azami-release-"));
  readonly assets = join(this.directory, "artifacts");
  readonly manifest = join(this.directory, "manifest.json");
  readonly statePath = join(this.directory, "state.json");
  readonly environment = {
    ...process.env,
    FIXTURE: shellPath(this.statePath),
    FIXTURE_BUN: shellPath(process.execPath),
    FIXTURE_COMMAND: shellPath(join(import.meta.dir, "test-candidate-command.ts")),
    RELEASE_TAG: tag,
    RELEASE_COMMIT: commit,
    GITHUB_REPOSITORY: "fixture/azami",
  };

  constructor() {
    mkdirSync(this.assets);
    for (const target of targets) {
      const name = "azami-" + target + ".tar.xz";
      const archive = "fixture archive";
      writeFileSync(join(this.assets, name), archive);
      const hash = createHash("sha256").update(archive).digest("hex");
      writeFileSync(join(this.assets, name + ".sha256"), hash + "  " + name + "\n");
    }
    writeJson(this.manifest, {
      announcement_tag: tag,
      announcement_is_prerelease: true,
      publish_prereleases: false,
      announcement_title: tag,
      artifacts: {},
    });
    this.setState({ commit });
  }

  state(): State {
    return JSON.parse(readFileSync(this.statePath, "utf8"));
  }

  setState(state: State) {
    writeJson(this.statePath, state);
  }

  updateState(values: Partial<State>) {
    this.setState({ ...this.state(), ...values });
  }

  updateManifest(values: Record<string, unknown>) {
    writeJson(this.manifest, { ...JSON.parse(readFileSync(this.manifest, "utf8")), ...values });
  }

  writes(): string[][] {
    return (this.state().calls ?? []).filter(([command]) => command === "release");
  }

  run(script: string, args: string[], env: Record<string, string> = {}) {
    // Source the actual release entry point with the original arguments. Keep
    // the fake commands local to this shell and launch Bun explicitly.
    // A child sh or explicit command gh would bypass these functions and run the real command.
    const wrapper = [
      'gh() { "$FIXTURE_BUN" "$FIXTURE_COMMAND" gh "$@"; }',
      'git() { "$FIXTURE_BUN" "$FIXTURE_COMMAND" git "$@"; }',
      '. "$0"',
    ].join("\n");
    return Bun.spawnSync(
      ["sh", "-c", wrapper, shellPath(join(import.meta.dir, script)), ...args],
      { env: { ...this.environment, ...env }, stdout: "pipe", stderr: "pipe" },
    );
  }

  publish() {
    return this.run("publish-candidate.sh", [shellPath(this.manifest), shellPath(this.assets)]);
  }
}

let fixture: Candidate;
beforeEach(() => {
  fixture = new Candidate();
});
afterEach(() => {
  rmSync(fixture.directory, { recursive: true, force: true });
});

function expectStatus(result: ReturnType<Candidate["run"]>, success: boolean) {
  expect(result.exitCode === 0, result.stderr.toString()).toBe(success);
}

test("create then verified noop", () => {
  expectStatus(fixture.publish(), true);
  fixture.updateState({ calls: [] });
  expectStatus(fixture.publish(), true);
  expect(fixture.writes()).toEqual([]);
});

test("lost responses resume missing only", () => {
  for (const key of ["lost_create", "lost_upload"]) {
    fixture.setState({ commit, [key]: true });
    expectStatus(fixture.publish(), false);
    fixture.updateState({ calls: [] });
    expectStatus(fixture.publish(), true);
    expect(fixture.writes().some((args) => args[1] === "create"), key).toBe(false);
  }
});

test("conflicting bytes and unknown state stop", () => {
  expectStatus(fixture.publish(), true);
  const release = fixture.state().release!;
  release.assets[0].digest = "sha256:" + "b".repeat(64);
  fixture.updateState({ release, calls: [] });
  expectStatus(fixture.publish(), false);
  expect(fixture.writes()).toEqual([]);
  fixture.updateState({ api_error: true, calls: [] });
  expectStatus(fixture.publish(), false);
  expect(fixture.writes()).toEqual([]);
});

test("bad classification and tag revision stop", () => {
  fixture.environment.RELEASE_TAG = "v0.0.3-dev";
  expectStatus(fixture.publish(), false);
  expect(fixture.writes()).toEqual([]);
  fixture.environment.RELEASE_TAG = tag;
  fixture.updateState({ commit: otherCommit });
  expectStatus(fixture.publish(), false);
  expect(fixture.writes()).toEqual([]);
});

test("release plan classification", () => {
  for (const prerelease of [true, false]) {
    fixture.updateManifest({ announcement_is_prerelease: prerelease });
    expectStatus(fixture.run("check-plan.sh", [shellPath(fixture.manifest), tag]), prerelease);
  }
});

test("release evidence requires all three successful jobs from one attempt and commit", () => {
  const evidence = join(fixture.directory, "evidence.json");
  const jobEvidence = join(fixture.directory, "jobs.json");
  const run = {
    id: 1234,
    run_attempt: 2,
    head_sha: commit,
    conclusion: "success",
    status: "completed",
    event: "workflow_dispatch",
    path: ".github/workflows/platform-check.yml",
  };
  const jobs = ["Linux (PostgreSQL 19)", "macOS", "Windows MSVC"].map((name) => ({
    name,
    run_id: run.id,
    run_attempt: run.run_attempt,
    head_sha: commit,
    status: "completed",
    conclusion: "success",
  }));
  const check = (success: boolean, selectedJobs = jobs, selectedRun = run) => {
    writeJson(evidence, selectedRun);
    writeJson(jobEvidence, { jobs: selectedJobs });
    expectStatus(
      fixture.run("check-evidence.sh", [commit, shellPath(evidence), shellPath(jobEvidence)]),
      success,
    );
  };

  check(true);
  for (const change of [
    { head_sha: otherCommit }, { conclusion: "failure" }, { event: "push" },
    { status: "in_progress" }, { path: ".github/workflows/release.yml" },
  ]) {
    check(false, jobs, { ...run, ...change });
  }
  for (const job of jobs) {
    check(false, jobs.filter((candidate) => candidate !== job));
    for (const change of [
      { conclusion: "failure" }, { conclusion: "skipped" }, { status: "in_progress" },
      { run_id: 42 }, { run_attempt: 1 }, { head_sha: otherCommit },
    ]) {
      check(false, jobs.map((candidate) => candidate === job ? { ...job, ...change } : candidate));
    }
  }
  check(false, [...jobs, jobs[0]]);
  expectStatus(fixture.run("check-evidence.sh", [commit, shellPath(evidence)]), false);
});

test("checkout revision mismatch is rejected", () => {
  for (const [head, expected, checkout] of [
    [commit, commit, commit],
    [otherCommit, commit, otherCommit],
    [commit, "", commit],
    [commit, commit, otherCommit],
  ]) {
    const result = fixture.run("check-revision.sh", [], {
      GITHUB_SHA: head,
      EXPECTED_COMMIT: expected,
      CHECKOUT_SHA: checkout,
    });
    expectStatus(result, head === expected && expected === checkout);
  }
});

test("metadata and checksum fail before writes", () => {
  expectStatus(fixture.publish(), true);
  const release = fixture.state().release!;
  release.prerelease = false;
  fixture.updateState({ release, calls: [] });
  expectStatus(fixture.publish(), false);
  expect(fixture.writes()).toEqual([]);
  // Restore valid metadata so it cannot hide a missed checksum failure.
  release.prerelease = true;
  fixture.updateState({ release, calls: [] });
  writeFileSync(join(fixture.assets, "azami-" + targets[0] + ".tar.xz"), "corrupt");
  expectStatus(fixture.publish(), false);
  expect(fixture.state().calls).toEqual([]);
});

test("stable plan and channel configuration", () => {
  fixture.updateManifest({ announcement_tag: stableTag, announcement_is_prerelease: false });
  expectStatus(fixture.run("check-plan.sh", [shellPath(fixture.manifest), stableTag]), true);
  const config = readFileSync(join(root, "Cargo.toml"), "utf8");
  for (const setting of ["installers = []", "publish-prereleases = false", "force-latest = false"]) {
    expect(config).toContain(setting);
  }
  const workflow = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  expect(workflow).toContain("!fromJson(needs.plan.outputs.val).announcement_is_prerelease");
  expect(workflow).toContain("publish-candidate.sh dist-manifest.json artifacts");
  expect(readFileSync(join(root, ".github/workflows/homebrew-bump.yml"), "utf8"))
    .toContain("stable v-prefixed tag");
});

test("image entry gates", () => {
  const check = readFileSync(join(root, ".github/workflows/server-image-check.yml"), "utf8");
  const publish = readFileSync(join(root, ".github/workflows/server-image-publish.yml"), "utf8");
  expect(check).toContain("'!v*-*'");
  expect(check).toContain("!contains(inputs.tag || github.ref_name, '-')");
  expect(publish).toContain("!contains(inputs.tag, '-')");
  for (const imageTag of [tag, "v0.0.3-dev", stableTag]) {
    expect(!imageTag.includes("-")).toBe(imageTag === stableTag);
  }
  expect(publish).toContain('docker push "$reference"');
});
