# Shared configuration startup latency

## Question

Does connecting the shared config loader add measurable overhead to
native CLI startup or prevent help and version output when a file is
invalid? This record applies to the CLI integration. The standalone
loader has no CLI call sites yet. Startup and resolver performance are
not measured in the file-loading or shared-resolver changes.

## Protocol

Compare CLI binaries built from the revisions immediately before and
after connecting the loader. Use the same release profile, toolchain,
Linux host, and resource limits. Run one process at a time with an
isolated HOME and an absolute XDG_CONFIG_HOME. Keep the toolchain,
environment, file contents, working directory, and output capture the
same between revisions. Measure with warmed filesystem caches and
report that condition.

Run `azami --help` and `azami --version` with an absent user file, a file
containing `version = 1` and `lang = "en"`, and a malformed versioned
file. Fix presentation to English and compare stdout, stderr, and exit
status. Record fixture digests and exact binary commands. Report
`azami config explain --json` separately once available, using the same
three fixtures. That command has no baseline before implementation.
Record its JSON and exit code for each fixture. The malformed input
must return exit 78 without echoing file contents.

Collect 30 A/A pairs for each startup command and fixture. Record the
95th percentile of absolute paired variation before running 30 A/B
pairs in alternating order. Use retired user-space instructions
(`instructions:u`) as the primary metric and report wall-clock p50 and
p95. Treat a consistent increase beyond A/A variation as a measurable
cost. Investigate a startup p95 increase above both A/A variation and
1 ms before accepting the integration. Stop the comparison if the
outputs differ unexpectedly or the measurement host is unstable.

Once the CLI uses the display preference lookup, record an explicit
language override in a separate startup series. Use a file that would
fail validation without the override. The override must preserve
successful help and version output. Compare this series separately
from the user-file lookup series because it skips file reads. Startup
overhead remains unmeasured until the CLI calls the lookup.

## Isolate source resolution

Measure an in-process batch separately from process startup. Load the
fixtures outside the timed batch. Use two cases for 10,000 resolutions
per sample. The first uses built-in operational defaults. The second
uses a versioned system file, a user file with a presentation preference,
and repository and Formation workflow settings. Include overlapping
Role guidance and a check selection replaced by an invocation. Consume
both the resolved values and their origins in the harness.

Pin the harness and fixture digests. Record retired instructions per
resolution and elapsed time per batch under the same A/A and alternating
A/B protocol. Use the first integrated resolver as the baseline for
future resolver changes. Keep this result separate from CLI startup
because it excludes process startup, file reads, and TOML parsing.

For verification preflight, exercise full-suite lookup in the resolver
harness with a configured entry point, a repository registration, and
neither. Run the lookup on already resolved policy, consume its entry
point and origin or its blocker, and keep check execution out of the
timed loop. Full-suite lookup latency has not been measured.

Measure Formation workflow parsing separately from resolution. Use
the same version 1 definition with no workflow and with representative
language, guidance, and shipping tables. Pin the TOML digests and time
only the validator against in-memory source text. Record instructions,
elapsed time, and equivalent typed output before comparing parser
changes. Workflow parsing latency has not been measured.

Measure explanation separately from resolution by reusing an already
resolved snapshot with system, user, repository, and Formation origins.
Include declared locks and compare the serialized public values and
source identifiers before comparing timings. Exclude argument parsing
and output streams from this measurement. Explanation serialization
latency has not been measured.

## Server configuration compatibility

Test absent, legacy server-only, and versioned shared files separately.
The legacy and versioned fixtures set the same effective listener
values. For a file-loading comparison, measure the server loader with
each fixture on warmed filesystem caches and consume the resulting
listener settings. Record retired instructions and elapsed time under
the A/A and alternating A/B protocol. Keep socket binding, database
migration, and readiness requests out of the timed loader comparison.
Server configuration load time has not been measured.
