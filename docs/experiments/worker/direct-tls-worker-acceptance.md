# Direct TLS Worker acceptance

## Pass criteria

Run a Formation on two hosts, with a central server on one host and a
Worker on the other. Use a disposable SQLite Ledger on the server host
in both directions. The Worker connects directly over TLS using a
certificate chained to a public CA. Repeat with the server and Worker
roles reversed. In each direction, require an authenticated Worker
connection, an observed pane binding, a delivered Assignment, matching
agent-hook evidence for a `turn_started` Receipt, a recorded Member
report, a closed Assignment, and a recorded Run end. Preserve uncertain
delivery outcomes and their evidence for reconciliation.

## Procedure

1. Give the server the full PEM certificate chain and corresponding
   PEM private key. Set `tls_cert` and `tls_key` to their locations in the
   protected deployment directory, or set `AZAMI_TLS_CERT` and
   `AZAMI_TLS_KEY`. Use a disposable SQLite Ledger and set
   `client_token_sha256` to the hash of an experiment-only Operator
   credential.
2. Bind the API to the server's address on the private network and an
   unused port. Leave the health listener on a separate loopback port.
   Run `azami server --config "$SERVER_CONFIG"` and check readiness on the
   server host with `azami server --config "$SERVER_CONFIG" --check-ready`.
3. Set the Worker origin to `https://$SERVER_CERT_NAME:$API_PORT`,
   using the DNS name on the certificate. Confirm TLS validation by
   hostname and a trusted chain from the Worker host. Issue the pairing
   input as an Operator and pass it to `azami worker join "$ORIGIN"`
   on standard input. Use the same origin for subsequent Worker and
   Member requests.
4. Run the Worker and receipt hook against the dedicated Herdr session
   with a shared, short private runtime directory. Give Codex its own
   configuration and fresh login. Follow the
   [Formation acceptance protocol](../formation/single-host-acceptance.md) for seating,
   Assignment delivery, and evidence. Use a synthetic prompt and apply
   the [Codex route limitation](../../adr/0004-delivery-and-state.md#known-limitations-in-v002)
   when selecting the test host.
5. Close the Assignment and Run, revoke the Worker, stop the fixture
   processes, and retire the temporary credentials and Ledger. Preserve
   sanitized phase outcomes. Keep the regular agent and Herdr settings
   outside the fixture.

## Isolated TLS rehearsal

The two rehearsal runs used disposable settings, a disposable Ledger,
and a self-signed leaf for a synthetic DNS name. Only the probe process
received the leaf as an explicit trust input.

| Check | Result |
| --- | --- |
| Non-loopback bind in a private network namespace | Missing TLS, bearer authentication, a complete PEM pair, or an explicit Ledger configuration each caused startup to fail. |
| PEM load, readiness, and authenticated RPC | Both rehearsal hosts reached readiness and answered over HTTP/2. The RPC returned 401 without the bearer and 200 with it. |
| Name verification | The probe rejected a DNS name absent from the certificate. |
| Worker trust | Both Worker clients rejected the untrusted leaf with `client_tls_failed` and exit 11. |
| Cleanup | Both servers stopped with exit 0 and both temporary TLS fixtures were removed. |

## Direct connections before agent login

The two debug builds use identical runtime source from `829c5ae7`. Each
host served its own public-CA certificate chain, and the other host ran
the Worker. Both directions used default client trust, a DNS origin that
matched the certificate, and separate disposable Ledgers.

| Observation | First direction | Reversed direction |
| --- | --- | --- |
| Server readiness and authenticated TLS RPC | Passed | Passed |
| Worker pairing and join over direct TLS | Passed | Passed |
| Current panes observed on the paired Node | 2 | 2 |
| Live session bindings | 0 | 0 |
| Run start with initial seating | `seat_identity_pending`, exit 5 | `seat_identity_pending`, exit 5 |
| Formation Events after the attempt | 0 | 0 |
| Worker revocation and fixture shutdown | Verified | Verified |

Both pairs of panes contained shells. The start command requires a
verified agent identity for each initial seat, so it refused to record
the Run in both directions. Both hosts' normal provider configurations
had zero receipt hook entries after the trial. The live Codex checks
below used a verified agent session.

## First live Codex direction

An isolated Codex login and the two fixture hook registrations allowed
one verified Codex pane to occupy the coordinator Role. A single-member
Formation submitted a synthetic Assignment to that Member over the
direct TLS connection. The Ledger recorded precisely one `turn_started`
Receipt with `agent_hook` provenance and a Delivery ID, native session
identity, and correlation digest that matched the recorded binding.

The first evidence query incorrectly filtered the Receipt by the
Assignment column. The Receipt is keyed by Delivery and its transition
payload carries the correlation evidence. Reading the recorded binding
and Receipt by Delivery verified the result without submitting input
again. The initial harness stopped the fixture and revoked the Worker
before settling the Assignment, so Run end remained pending in the
disposable Ledger.

A second Run in the same direction used the corrected Receipt query.
The Member reported the observed receipt evidence and closed the
Assignment. The Operator ended the Run with exit 0, and the Ledger
contained one `run_ended` Event for that Run. The Worker credential was
then revoked and the fixture processes stopped. The original trial and
this successful lifecycle check have separate Run identities.

## Reversed live Codex direction

The reversed run used a fresh pairing and an isolated Codex login.
Codex warned that it could not create helper PATH aliases because its
configuration directory was under the system temporary directory. With
that directory in place, the Worker joined over direct TLS and seated
the verified Codex pane. The Assignment produced one correlated
`turn_started` Receipt with `agent_hook` provenance. The Member reported
the evidence and closed the Assignment. Run end returned exit 0, and
the Ledger contained one `run_ended` Event for the Run.

The synthetic Assignment used no tools. The warning did not prevent
seating, Delivery, or receipt recording in this run. Helper commands
such as `apply_patch` were outside this check.

## Codex cleanup

The Workers were revoked and the fixture processes stopped. On both
hosts, logout in the isolated Codex configuration returned exit 0 and
the local credential file was absent afterward. The experimental
certificate chain and private key copies were removed from both hosts.
The normal Claude Code and Codex hook settings had zero receipt hook
matches before and after the experiment. The temporary data directories
were removed from both hosts, including the disposable Ledgers.

## Live Claude Code delivery

The first placement used the first host as server. The reversed
placement exchanged the server and Worker roles. Both used direct TLS
with public CA trust, a disposable SQLite Ledger, and one verified
Claude Code 2.1.345 pane. Each successful Run issued a synthetic
Assignment to the single seated Member.

The documentation baseline, `774bd729`, lacks native Claude Code input
support on the Worker host used in the first placement. That placement
used the two route candidates listed below.

| Placement | Azami debug revision on both hosts | Observed result |
| --- | --- | --- |
| Reversed placement | `774bd729` | The Worker joined and seated the pane. One matching response and one correlated `turn_started` Receipt were observed. |
| First placement, earlier route candidate | `db81144d` | The corrected fixture produced one matching response and one correlated `turn_started` Receipt. Review rejected the candidate's fixed list of Claude Code versions because an agent update could disable delivery. |
| First placement, updated route candidate | `e115afc7` | The Worker joined and seated the pane. One matching response and one correlated `turn_started` Receipt were observed after the version list was removed. |

In each successful Run, the Receipt had `agent_hook` provenance, the
Ledger stored the Member's report, Assignment close and Run end
returned exit 0, and the Ledger recorded one `run_ended` Event.

An initial Run on `db81144d` seated the pane and recorded
`no_eligible_native_route` before input admission. Setting
`XDG_RUNTIME_DIR` for the entire Claude Code process placed the native
socket outside the location the Worker checked. The pane received no
input, and the Ledger recorded no Receipt. The Run remained open when
the disposable Ledger was removed. The corrected fixture used a new Run
and passed `XDG_RUNTIME_DIR` only to the receipt hook.

The Herdr `SessionStart` hook exposed the native session identity. In
the first placement, Claude Code reused the existing login and loaded
one receipt hook from a fixture settings file. The reversed placement
used an isolated login.

The fixture Workers and servers stopped. Worker registrations were
revoked, and the disposable Ledgers and experimental certificate copies
were removed. The isolated Claude Code logout returned exit 0. The
existing Claude Code login and Herdr state hook were retained. After
cleanup, both hosts' normal Claude Code and Codex settings had zero
receipt hooks.

## PostgreSQL 19 live delivery

The first placement passed the PostgreSQL 19 part of the
[second-machine Worker check](../formation/single-host-acceptance.md#second-machine-worker-acceptance).
The reversed placement was not run with PostgreSQL. The earlier SQLite
trials cover both placements. This trial used Azami revision `4a2eda16`
on both hosts and replaced the procedure's SQLite Ledger with a
disposable PostgreSQL 19
database marked for the experiment and reached through a Unix socket.
Server migration and `--check-ready` both returned exit 0. The remote
Worker paired and joined over direct TLS with public CA trust.

One Run seated a coordinator and two Members, one in a Claude Code pane
and one in a Codex pane. The coordinator issued one synthetic
Assignment to each Member. The Ledger recorded one `turn_started`
Receipt per Assignment with `agent_hook` provenance and a Delivery ID,
native session identity, and correlation digest matching its recorded
binding. Each pane produced its expected response once. Both Members
reported their results, the coordinator closed both Assignments, and
Run end returned exit 0. The Ledger contained one `run_ended` Event.
The retained evidence reports counts and correlation results. It did
not retain the individual Run, Assignment, Delivery, Receipt, or
report IDs from the disposable Ledger.

Early trials exposed two fixture problems. The first stopped before
seating because the Codex SessionStart hook received the session
identity without the Herdr routing environment. The cause of the
missing environment was not established. A trusted hook in the
disposable Codex project supplied the fixture pane and Herdr connection
to the installed Herdr integration. The next trial stopped after the
first Assignment was issued because the evidence reader treated the
Ledger event type and serialized transition key as the same field.
The completed trial used a fresh database and a new Run with a
corrected reader.

The Worker registration was revoked. The server, Worker, PostgreSQL
instance, and fixture Herdr session stopped. The disposable databases,
experimental certificate copies, and experiment credentials were
removed. The Worker host retained its existing Claude Code and Codex
logins. Its normal hook settings contained no Azami receipt hook after
cleanup.

## VM deployment and live replacement

This December 11–12, 2026 exercise used a Linux amd64 VM, a containerized
server, a PostgreSQL 19 Ledger, and separate Linux and macOS Worker
fixtures. Both Workers connected directly to the VM over a private
network. The table separates network verification, readiness, and Ledger
comparison. The agent outcomes below apply to the indicated revisions.

| Stage | Observed result |
| --- | --- |
| 1. Initial deployment | The server at `449b1a77` reached readiness after its container could resolve the database hostname. The readiness command exited 0. |
| 2. Direct TLS | Both clients verified the certificate and hostname, negotiated TLS 1.3 and ALPN `h2`, and received HTTP/2 401 before authentication and 200 after Operator authentication. Both Workers reported current panes. Each network probe took a direct route, with a 2 ms round trip from Linux and 1 ms from macOS. |
| 3. First live replacement | The server moved from `449b1a77` to `e3b1c5ce`. Readiness returned in 13.04 s. All 25 compared Ledger rows for two continuing Runs matched before and after, including session bindings and input admissions. Receipt counts and CLI status matched. Peak server RSS was 17,904 KiB. |
| Final live replacement | The server moved from `e3b1c5ce` to `1bfe00ec`. Readiness returned in 9.81 s. All 39 compared Ledger rows across three continuing Runs matched by hash. The ended Run still had 12 rows, and CLI status matched before and after. Peak server RSS was 18,284 KiB. |

Each replacement time covers one stop request through successful
readiness, including backup. Each peak RSS refers to the server in that
replacement. The timings describe two live exercises at different
revisions. The round trips are single direct-route observations per
client and measure the network path only.

The early trials used the same PostgreSQL-backed VM fixture. Receipt
results depend on the runtime and installed hook, so compare each
route at the observed revision.

| Revision | Codex | Claude Code |
| --- | --- | --- |
| `449b1a77` | Returned a response without a `turn_started` Receipt. | Bypass mode held the peer Message. |
| `e3b1c5ce` | Reused the earlier hook and again produced no Receipt. | Completed the lifecycle with default permissions. |

### Final acceptance at 1bfe00ec

The server and both Workers ran `1bfe00ec`, and the final test panes used
receipt hooks installed from the same revision.

| Agent and mode | Result |
| --- | --- |
| Codex | The installed hook targeted the registered Worker's socket. One input and one exact response produced one `turn_started` Receipt from `agent_hook`. The report was saved and read, the Assignment closed, and the Run ended. |
| Claude Code, default permissions | The pane accepted one input and returned one exact response without approval. A matching `turn_started` Receipt and report were recorded. A fixture pane identity conflict required replacing the coordinator for report readback and close. The original Assignment closed without another Delivery, and the Run ended. |
| Claude Code, bypass permissions | Operator status and coordinator inbox gave conditional approval guidance for the held Delivery. The first two dialogs expired. The Operator approved the original held Message of a subsequent Delivery once. That Delivery produced one input, one exact response, and one `turn_started` Receipt. The report was saved and read, the Assignment closed, and the Run ended. |

### Unresolved observations and retained Runs

- After both bypass dialogs expired in Claude Code, the corresponding
  Deliveries stayed pending as `handoff_outcome_unknown` in Azami. The
  approval guidance remained visible in Operator status and in the
  retry's coordinator inbox. The Ledger-backed status sequence stayed
  unchanged for both Runs, and neither Delivery acquired a Receipt or
  a recorded abandonment. The assignee inboxes showed the original
  Assignments with no expiry notice. Claude Code 2.1.345 describes a
  five-minute default in its built-in guidance. The actual expiry intervals
  were not measured.
- After the fixture coordinator was reseated in the default-permission
  trial, the coordinator inbox for the first expired bypass Run returned
  `client_member_credential_rejected` (exit 15). Its post-expiry
  coordinator view remains unconfirmed.
- Codex requested review of changed hooks after reinstallation. The
  acceptance pane trusted the updated receipt hook before delivery.
  A separate pane reported three new or changed hooks and was left
  awaiting review.
- At the end of final acceptance, five Runs remained open, each with one
  pending Delivery. Three continued through the live replacements. The
  other two came from the original and retried bypass attempts whose
  approvals expired during final acceptance.

### VM reboot and automatic recovery

The reboot comparison used four Runs selected before the live replacement
to `1bfe00ec`: the three continuing Runs and one ended Run from that
replacement. The two later open Runs from the expired bypass attempts
fell outside the comparison. Their Ledger state across the reboots
remains unverified.

In the first reboot, Docker started before the VPN address was assigned.
The configured port bind failed and the server container did not start
automatically. The compared Ledger data matched before and after the reboot.

Before the second reboot, the deployment was configured to wait for the VPN
address before starting Docker. The container started without intervention
and passed readiness about 40 seconds after the reboot request. The
Ledger rows and hashes for all four selected Runs matched before and
after the reboot. Both existing Worker processes reconnected without
intervention, and their pane observations returned to `current`. An
Operator call during the outage returned `client_deadline_exceeded`.
An Operator call after recovery succeeded.

The Worker logs did not record the reconnections. Reconnection was
observed through the returning pane observations on both Workers.
