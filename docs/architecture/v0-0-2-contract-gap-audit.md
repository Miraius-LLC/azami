# v0.0.2 contract gap audit

This audit records how the merged designs address the cross-change findings
for the [v0.0.2 roadmap](../roadmap/v0-0-2.md). The roadmap owns release
scope, implementation order, live acceptance, and latency targets.
OpenSpec changes own the requirements. The rows below identify where to
look when a producer and a consumer disagree about a shared contract.
This snapshot covers the designs and evidence present at `fb41266`.

**Covered** means the cited designs address the finding. **Deferred** marks
work after v0.0.2. Implementation and live acceptance evidence is tracked
separately.

| ID | Finding | Contract owner | Design coverage and evidence |
| --- | --- | --- | --- |
| P1 | Bind Herdr text submission to the expected session at the time of input. | Plugin host services, Message delivery | Covered by the [host submission precondition][plugin] and the [Delivery deferral requirements][delivery]. |
| P2 | Correlate an agent-side Receipt with the original Delivery and session. | Message delivery | Covered. The [Delivery requirements][delivery] specify hook installation, token binding, and rejection of mismatched evidence. |
| P3 | Gate new Event writes during server replacement. | Run lifecycle | Covered. The [lifecycle requirements][lifecycle] specify reader activation and preservation of earlier payload versions. |
| P4 | Keep Candidate acceptance, Integration outcome, and Assignment closure distinct. | Run lifecycle, Manual integration | Covered. [ADR 0008][integration-adr] defines the separation. [Manual integration][integration] binds code closure to the verified landing and verifier actor. |
| P5 | Distinguish a failed rule, inconclusive evidence, an exception, and acceptance. | Manual integration | Covered for coordinator acceptance and recorded handoff. See the disposition and authorization cases in [Manual integration][integration]. Automatic Candidate acceptance and its tests are deferred. |
| P6 | Confirm integration through Git ancestry and keep cleanup separate. | Manual integration, Nodes and checks | Covered. [Manual integration][integration] requires Candidate-head ancestry at the observed target tip. The [cleanup rules][cleanup] describe the separate cleanup decision. |
| P7 | Keep check and review policy in the repository configuration contract. | Shared configuration, Manual integration | Covered. [ADR 0007][phase], [Nodes and checks][nodes], and the [key registry][keys] refer to repository policy. The [manual integration spec][integration] rejects coordinator review waivers. |
| P8 | Stage picker observation and seating ahead of Delivery results. | Herdr picker, Message delivery | Covered. The [picker proposal][picker] scopes the initial operation. The [picker design][picker-design] describes the follow-up read of the server’s Delivery result. |
| P9 | Carry the recorded language tag through guidance and rendering. | Run lifecycle, Message delivery, Localization | Covered. [Lifecycle][lifecycle] records `communication_tag`. [Delivery][delivery] stores the key and named arguments. [Localization][i18n] owns the rendering contract. |
| P10 | Attribute a fixed-commit repository read. | Worker connection | Covered. [Worker connection][worker] specifies the resolved commit, blob evidence, and server attribution. [Manual integration][integration] applies the read contract to Candidate policy. |
| P11 | Give observation, guarded input, and provider settings one public host contract. | Plugin host services | Covered. The [plugin host requirements][plugin] own all three interfaces, their compatibility gate, and dependency boundaries. |
| P12 | Validate picker seating against the server's observation view. | Worker connection, Herdr picker, Run lifecycle | Covered. [Worker connection][worker] owns observation revisions. [Picker][picker] and [lifecycle][lifecycle] use them to reject stale seating. |
| P13 | Preserve separate Operator and coordinator Member authority and bind Member tokens to a session. | Run lifecycle, Worker connection | Covered. [Lifecycle][lifecycle] defines actor provenance. [Worker connection][worker] owns issuance and validation. The [CLI][cli] and [picker][picker] consume those contracts. |
| P14 | Declare the Shipper Role and settle withdrawn authorizations before Run end. | Run lifecycle, Manual integration | Covered. [Lifecycle][lifecycle] defines the Role and Run-end gate. [Manual integration][integration] keeps unresolved Git effects pending after withdrawal. |
| P15 | Publish the setting inventory and show where resolved values came from. | Shared configuration, Server client | Covered. The [configuration guide][config] lists the configuration sources. The [key registry][keys] defines the allowed sources and lockability for each key. The [client design][client] uses resolved inputs. |
| P16 | Keep the authority of deployment and user locks distinct. | Shared configuration, Manual integration | Covered by the server and local user lock rules in the [key registry][keys] and their authority boundary in [ADR 0008][integration-adr]. Deployment-lock enforcement for automatic Candidate acceptance is deferred with that workflow. |
| P17 | Keep localization and handoff in separate reusable packages. | Localization, Message delivery | Covered. [Localization][i18n] owns rendering. [Message delivery][delivery] owns handoff and evidence. |
| P18 | Use a shared application path for authorized Run operations. | Run lifecycle, Server client | Covered. The [lifecycle design][lifecycle-design] and [client design][client] define the central operation boundary. See the [roadmap package boundaries][roadmap-packages] for placement. |
| P19 | Specify repository and server configuration sources and compatibility. | Shared configuration | Covered. The [configuration guide][config] and [shared configuration design][config-design] define repository discovery, deployment sources, and the transition for existing server configuration. |
| P20 | Scope seating conflicts to affected bindings and open Assignments. | Run lifecycle | Covered. The [lifecycle requirements][lifecycle] specify atomic seating changes and explicit handover for affected work. |
| P21 | Keep Event definitions separate from lifecycle failures. | Run lifecycle | Covered. The [lifecycle design][lifecycle-design] records Events and command failures separately. |
| P22 | Use consistent terms for the human actor, Candidate decision, Integration outcome, and Shipper Role. | Project glossary, ADR 0008 | Covered. The [glossary][glossary] and [ADR 0008][integration-adr] supply the terms used by the [lifecycle][lifecycle], [CLI][cli], and [manual integration][integration] contracts. |
| P23 | Show Formation name, Run start time, and Herdr pane labels in the picker. | Herdr picker | Covered. The [picker design][picker-design] defines these fields and their presentation. |
| P24 | Base a quota notice on evidence from the affected session. | Message delivery | Covered. The [Delivery requirements][delivery] and [delivery decision][delivery-decision] both require explicit rejection tied to the affected session. |
| P25 | Resolve the runtime alias and use ordered native routes. | AgentDefinition, Message delivery | Covered. The [runtime definitions][runtime] and [Delivery requirements][delivery] separate static adapter order from live eligibility. |
| P26 | Recover Delivery handoff from persisted state. | Message delivery, Manual integration | Covered. [Delivery recovery][delivery-recovery] defines when the server can offer pending work again and when uncertain input requires reconciliation. |
| P27 | Define latency targets and distinguish deterministic CI from live measurement. | Run lifecycle, Message delivery, Release roadmap | Covered. The [lifecycle design][lifecycle-design] and [Delivery design][delivery-design] own their path budgets. See the [roadmap latency checks][roadmap-latency] for the combined plan. |

## Pairing follow-up

The [Worker connection contract][worker] specifies Worker pairing issuance,
expiry, and redemption. The [Worker connection design][worker-design]
explains how pairing relates to the stream, and the [client contract][client-spec]
defines how the client handles invalid, expired, or revoked input. The
[v0.0.3 private-network pairing plan][private-network-pairing] tracks
the remaining Client enrollment and certificate trust work.

## Evidence boundaries

The [picker read experiment][picker-read] covers the wire and client
fixture for P12. The [client latency experiment][client-latency] and
[plugin host latency experiment][plugin-latency] measure different paths
for P27. The latter uses a fake host and measures local provider behavior.
Use the [roadmap acceptance plan][roadmap-acceptance] for live Run
verification and the [experiment guide][experiments] to record its results.

Distribution settings live in [workspace Cargo metadata][workspace-cargo]
and the [azami package opt-in][azami-cargo]. The [distribution decision][dist]
records plan equivalence and CI configuration validation. Those checks cover
packaging. The [release verification record](../release/v0-0-2.md#release-verification)
tracks installation and upgrade checks separately from live Run acceptance.

[delivery-recovery]: ../adr/0004-delivery-and-state.md#updates-and-leases
[roadmap-packages]: ../roadmap/v0-0-2.md#package-boundaries
[roadmap-latency]: ../roadmap/v0-0-2.md#latency-checks
[private-network-pairing]: ../roadmap/v0-0-3.md#private-network-pairing
[roadmap-acceptance]: ../roadmap/v0-0-2.md#acceptance-and-latency
[plugin]: ../../openspec/changes/extend-plugin-host-services/specs/plugin-host-services/spec.md
[delivery]: ../../openspec/changes/add-message-delivery/specs/message-delivery/spec.md
[delivery-decision]: ../experiments/decisions/worker-message-delivery.md#quota-notices-after-v002
[delivery-design]: ../../openspec/changes/add-message-delivery/design.md
[lifecycle]: ../../openspec/changes/establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md
[lifecycle-design]: ../../openspec/changes/establish-formation-run-lifecycle/design.md
[integration-adr]: ../adr/0008-separate-formation-from-integration.md
[integration]: ../../openspec/changes/record-manual-integration/specs/manual-integration/spec.md
[keys]: ../../openspec/changes/add-shared-config/keys.md
[cleanup]: nodes-and-checks.md#cleanup-after-integration
[nodes]: nodes-and-checks.md
[phase]: ../adr/0007-phase-1-scope-and-central-server.md
[picker]: ../../openspec/changes/add-herdr-formation-picker/proposal.md
[picker-design]: ../../openspec/changes/add-herdr-formation-picker/design.md
[i18n]: ../../openspec/changes/add-localized-messages/design.md
[worker]: ../../openspec/changes/connect-workers-to-server/specs/worker-connection/spec.md
[worker-design]: ../../openspec/changes/connect-workers-to-server/design.md#pairing-and-the-stream
[cli]: ../../openspec/changes/expose-formation-cli/proposal.md
[config]: ../configuration.md
[config-design]: ../../openspec/changes/add-shared-config/design.md
[client]: ../../openspec/changes/add-server-client/design.md
[client-spec]: ../../openspec/changes/add-server-client/specs/server-client/spec.md
[glossary]: ../../CONTEXT.md
[runtime]: ../../packages/agent-runtime/definitions/
[picker-read]: ../experiments/server/picker-read-contract.md
[plugin-latency]: ../experiments/server/plugin-host-provider-latency.md
[client-latency]: ../experiments/client/connect-latency.md
[experiments]: ../experiments/README.md
[workspace-cargo]: ../../Cargo.toml
[azami-cargo]: ../../apps/azami/Cargo.toml
[dist]: ../experiments/decisions/dist-cargo-metadata.md
