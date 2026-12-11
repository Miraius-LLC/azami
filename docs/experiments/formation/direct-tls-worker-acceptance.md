# Direct TLS Worker acceptance

## Pass criteria

Run a Formation on two hosts, with a central server on one host and a
Worker on the other. The Worker connects directly over TLS using a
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
   [Formation acceptance protocol](single-host-acceptance.md) for seating,
   Assignment delivery, and evidence. Use a synthetic prompt and apply
   the [Codex route limitation](../../release.md#known-limitations-in-v002)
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
used separate route candidates. Its results apply to the tested
candidate builds and leave the baseline's support unchanged.

| Placement | azami debug revision on both hosts | Observed result |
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
