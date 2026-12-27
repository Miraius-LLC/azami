# Operator authentication by code

Source baseline: develop `d135a5fb`. This is source and standards research.

## Recommendation

Build on the existing
[private-network enrollment change](../../openspec/changes/archive/2026-12-28-trust-private-network-certificates/design.md).
A new Client runs `azami login <server>`, and a Worker runs
`azami worker join <server>`. Both start the same short-code request.
Use `azami approve` in a terminal authenticated with the configured
deployment Operator at the exact origin. The approver must compare
the live phrase on the intended device and confirm the displayed
effects. An enrolled Operator Client cannot approve other enrollments.
A later Web UI could use the same Server approval once its session can
establish Operator authority. Worker and Member credentials cannot
approve either scope.

Reuse the current deployment Operator identity and Team ownership. Give
each Client installation a separate revocable credential. Keep Worker
credentials limited to Worker authority and bound to an authenticated
Node. Existing deployments keep the static token path. New deployments
use the existing configured Operator bootstrap in this release. Server-local first-code is a separate follow-up.

## How many steps does a new machine take?

Assume an existing Operator, a new machine that needs both scopes, a
configured Server origin with working TLS, an authenticated terminal
selected at that origin, empty enrollment slots, and no storage failure.
The input counts include values supplied via redirected stdin or other
documented channels, as well as manual entry. For combined registration
both supported stores must be owned by the same OS account. Two accounts
use separate approvals in this release.
Count explicit command invocations, the times a user supplies a
credential, short code, or verification phrase, and affirmative
confirmations separately.
Pairing token issuance itself authorizes the current Worker input.
Exclude installing Azami, entering the origin, network setup, and
starting the Worker service. These are counts from the command
contracts, not measured timings.

| Workflow | Commands or shell actions | Secret, code and phrase entries | Explicit approval confirmations | Result |
| --- | --- | --- | --- | --- |
| Today, Worker plus saved Operator | **3:** `worker pairing SERVER`, `worker join SERVER`, `operator save` | **3:** Operator token to pairing, pairing input to join, Operator token to save. The joining machine receives the pairing input and the deployment Operator bearer. | **0** additional confirmations for an empty destination | Durable Worker and saved Operator credentials, with the same deployment-wide Operator bearer copied to the machine. |
| Today, Worker plus `AZAMI_TOKEN` | **3:** pairing, join, shell export of `AZAMI_TOKEN` | **3:** Operator token to pairing, pairing input to join, Operator token into the environment. | **0** additional confirmations for an empty destination | Durable Worker, shell-scoped Operator access. Repeat export in new shells unless persisted separately. A command prefix would supply the token again for that invocation. |
| Proposed, separate short-code requests | **4:** `login`, `worker join`, and `approve` twice | **2** short codes + **2** live verification phrases, **0** manual bearer entries. | **2** | Durable credentials with separate scopes. Use when different owners or distinct approvals are appropriate. |
| Proposed, combined short-code request | **2:** `login SERVER --with-worker` and `approve` | **1** short code + **1** live verification phrase, **0** manual bearer entries. | **1**, naming both scopes | Durable, distinct Worker and Operator credentials; the Worker retains its own Node and store. |

The counts cover the first successful setup. After a compatible reinstall
or update, zero new approvals should be required when the account and
credential stores survive. A fenced Server replacement can also
require zero new approvals when it preserves the exact final registry
and authenticated origin. Backup recovery outside that handoff requires
a reset and fresh approvals for Worker and enrolled Operator credentials.
A fresh-Ledger cutover or lost credentials can also require approval. A temporary Keychain error should cost a
storage repair and resuming the same approved attempt, with zero further
code entries within the recovery window. An explicit credential rotation
proves the current scoped credential and keeps the same registration.
Worker rotation never grants Operator authority.

## New-machine setup inventory

A supported new machine joining an existing deployment can run
`brew install azami` and then interactive `azami setup`. Setup shows a checklist of
applicable local components and can then continue into optional
registration against one verified Server origin. The requested scope or
explicit combination of scopes still takes one approval. Standalone
registration remains available, including after non-interactive setup. External prerequisites,
provider-controlled consent, and exceptional trust or recovery conditions
are shown below. The target is a workflow, not a claim about current
command availability.

| Today on a new machine | Target stage | What the user still does or supplies |
| --- | --- | --- |
| Install a matching Azami binary using the published package or verified archive, or build from source. | **Install.** Choose the supported package or archive and verify the executable version. | Choose an installation channel. Rust, Git, and a linker are required only for the source route. |
| Put Azami on PATH in the terminal, the Herdr launch context, and the Worker service environment. | **Install.** Make the package's stable executable discoverable and record the absolute service entry. Verify the contexts that actually launch it. | Resolve conflicts or a nonstandard shell path when needed. Shell profile edits remain opt-in. |
| Install Herdr and the chosen provider CLI, such as Codex or Claude Code, then authenticate to that provider. | **Install prerequisites.** Detect compatible tools and identify what is missing. Use the provider's own sign-in where needed. | Install or update external tools and finish provider sign-in or organization consent. That credential stays with the provider. |
| Install the chosen Herdr agent integration, such as `herdr integration install codex`, and bring up the intended Herdr session. | **Install.** Set up the integration for the selected provider and identify the session before registration finishes. | Choose a provider or named session when ambiguous. Sign-in and session creation belong to the user. |
| Run `azami skills install` for the providers in use. | **Install.** Install the bundled role skills in the chosen provider directories. | Review destinations and resolve edited or foreign files if they conflict. |
| Link the Herdr picker manifest under `plugins/herdr/popup` in a development checkout. Published plugin installation remains pending at the baseline. | **Install**, when the picker is selected. A target installer can register the packaged manifest and include explicit enablement in the install review. | Approve plugin enablement when chosen. The picker remains optional for a CLI-only machine. |
| Run `azami hooks install` and complete any agent hook trust prompt. Codex records its Worker socket when hooks are installed. | **Install.** Place Azami-owned hooks using the chosen runtime and the same user context as the Worker. | Confirm any provider-managed trust prompt and resolve conflicting hook ownership. |
| Select the Herdr provider socket and matching HOME and XDG runtime. Current manual starts can need `AZAMI_WORKER_PROVIDER_SOCKET`. | **Install.** Detect and verify the intended local endpoint and capture its non-secret settings. | Choose the intended session or correct an unavailable explicit endpoint. |
| Run `azami worker install` for launchd or systemd user startup, or run `azami worker start` manually. | **Install** prepares the service plan and selected executable, PATH and socket. **Register** finishes service installation or starts the selected foreground mode after the credential is saved. | Choose managed startup or foreground use. Service-manager access and the selected OS account remain required. |
| Set Client `server_url` in user configuration or use `AZAMI_SERVER_URL`. Give Worker join an explicit origin, which it saves for the Worker. | **Register.** Receive one origin from the explicit registration entry point or a trusted invitation. Verify it, then persist the approved canonical origin for the requested supported roles in managed settings. | Supply or select the origin once. No hand-edited TOML or shell export in the normal path. Resolve effective policy or environment conflicts explicitly. |
| Reach the Server API and verify TLS. A private CA deployment can need a trust package transferred and imported. | **Register** verifies the selected origin and uses platform or existing provisioned trust. | Network reachability and any out-of-band private CA provisioning remain prerequisites where required. Tentative first contact stays gated on security review. |
| On an Operator device run `worker pairing SERVER` with the Operator bearer on stdin. On the new device enter its pairing input at `worker join SERVER`. | **Register.** Show the short code and confirm it on an authenticated Operator device. Store the resulting Worker credential and exact origin in the existing protected Worker store. | Enter the code and confirm the displayed scope once. The existing pairing-input route remains available for explicit automation and recovery. |
| For Operator use, transport the shared bearer, then run `operator save` or supply `AZAMI_TOKEN` in a shell. | **Register**, when Operator access is requested. Save the new Client credential through the existing keyring or safe protected-file path. Combined setup uses the same approval as Worker registration. | Explicitly choose Operator access. Resolve a storage failure before activation; explicit automation tokens and the saved-credential TTY rules still apply. |
| Inspect Worker status and confirm the connected Node and local observation path. | **Register.** Verify the Worker connection, expected Node and provider reachability. | An agent pane may be started later. A running agent session or seat is a workload step. |
| Start agent panes, create a Team, seat Members, and assign work. | **After setup.** These are workload operations and do not enroll the machine. | Choose the project, panes, Team and Tasks. |

This inventory follows the [getting-started guide](../getting-started.md),
[remote enrollment](../operations/server.md#connect-a-worker-on-another-machine),
[macOS Worker service](../worker-service.md),
[Linux Worker service](../worker-service-linux.md),
[agent integrations and picker](../architecture/agent-and-shell-integration.md),
and [configuration precedence](../configuration.md). Server deployment and
first-Operator bootstrap happen separately. For supported paths, interactive
install consent and local checks happen in the install stage; code approval
and managed origin storage happen in the registration stage. An approval
code alone cannot locate a Server. Registration starts with an explicit
origin or a trusted invitation before the code is issued.

The [setup spec](../../openspec/changes/archive/2026-12-28-trust-private-network-certificates/specs/local-machine-setup/spec.md)
owns acceptance for local installation and the optional registration handoff.

## Setup argument precedents

The table covers the specific commands shown. A dash means the cited
interface does not document a comparable option.

| Command | Prompts and unattended mode | Selection | Preview | Source |
| --- | --- | --- | --- | --- |
| Homebrew bootstrap | `NONINTERACTIVE=1` skips prompts. The script also switches for `CI` or non-TTY stdin, with an `INTERACTIVE` override for the latter. | `--path` sets a custom prefix. | — | [Installation](https://docs.brew.sh/Installation), [installer source](https://github.com/Homebrew/install/blob/main/install.sh) |
| `rustup-init` | `-y` / `--yes` skips confirmation. | `--default-toolchain`, `--profile`, `--component`, `--target`, and `--no-modify-path` separate choices from consent. | — | [Installer usage](https://github.com/rust-lang/rustup/blob/main/rustup-init.sh) |
| `apt-get install` | `-y` / `--assume-yes` answers APT prompts, with safety exceptions. `DEBIAN_FRONTEND=noninteractive` separately selects the debconf frontend. | Named packages and separate dependency flags. | `-s` / `--dry-run` simulates package operations. | [apt-get(8)](https://manpages.debian.org/bookworm/apt/apt-get.8.en.html), [debconf(7)](https://manpages.debian.org/bookworm/debconf-doc/debconf.7.en.html) |
| `npm init` | The default questionnaire can be skipped with `-y` / `--yes`. | Initializer argument and flags such as `--scope`. | — | [npm init](https://docs.npmjs.com/cli/v11/commands/npm-init/) |
| `gh auth login` | Interactive browser flow by default. `--with-token` explicitly reads a credential from stdin. | `--hostname` and `--git-protocol` select the target and protocol. | — | [gh auth login](https://cli.github.com/manual/gh_auth_login) |
| Claude Code native installer | The documented shell pipeline runs installation directly. | The installer accepts a channel or version argument. | — | [Advanced setup](https://code.claude.com/docs/en/setup#install-a-specific-version) |
| Codex standalone installer | `CODEX_NON_INTERACTIVE=1` skips prompts. | `--release VERSION` selects the release. | — | [Installer source](https://github.com/openai/codex/blob/main/scripts/install/install.sh) |
| `mise install` | Mise offers `--yes` and `MISE_YES`, and enables its yes setting when `CI` is set. | Explicit tool/version arguments narrow the configured tools. | `-n` / `--dry-run` reports tools it would install. | [Install command](https://mise.jdx.dev/cli/install.html), [yes setting](https://mise.jdx.dev/configuration/settings.html#yes) |
| Oh My Zsh installer | `--unattended` or non-TTY stdin suppresses shell switching, launching Zsh, and overwrite confirmation. | `--skip-chsh` and `--keep-zshrc` control specific effects. | — | [Installer source](https://github.com/ohmyzsh/ohmyzsh/blob/master/tools/install.sh) |
| `poetry install` | Global `-n` / `--no-interaction` suppresses questions. | `--with`, `--without`, and `--only` select dependency groups. | `--dry-run` shows installer operations. | [Commands](https://python-poetry.org/docs/cli/) |
| Terraform | Preview is a separate `plan` command. | — | Running `plan` without saving a file produces a speculative preview. | [Plan command](https://developer.hashicorp.com/terraform/cli/commands/plan) |
| GitHub Actions | The runner supplies `CI=true` as environment context. Each tool decides what it means. | — | — | [Default variables](https://docs.github.com/en/actions/reference/workflows-and-actions/variables#default-environment-variables) |

The [setup design](../../openspec/changes/archive/2026-12-28-trust-private-network-certificates/design.md#setup-arguments)
records which conventions Azami adopts.

## Existing boundaries and what to reuse

| Area | Behavior at the baseline | Reuse |
| --- | --- | --- |
| Operator issuance and verification | The administrator generates a random Client token and configures its SHA-256 digest as `client_token_sha256`. The Server compares bearer digests and maps the Client credential to the deployment Operator. The principal's stable identity is `operator`. The static Operator token has no per-installation expiry or revocation. | Keep bootstrap and the principal. Recognize enrolled Operator credentials for Team operations. Keep enrollment management restricted to the configured deployment Operator across old and new routes. Keep Worker and Member scopes separate. [Server setup](../operations/server.md#deploy-a-container) · [Server authentication](../../apps/server/src/lib.rs) · [Principal](../../packages/application/src/authorization.rs) |
| Worker pairing and enrollment | An Operator issues an origin-bound, high-entropy, expiring input. The Server stores its digest and atomically consumes it when enrolling a Worker. Worker enrollment generates and returns a distinct scoped credential. Member credentials instead come from a Worker-verified seat. | Reuse the storage transaction, database-time expiry, scope separation, admission and typed diagnostics. Keep the Operator flow out of Worker pairing tables and the Worker-only enrollment RPC. The short approval code must never act as a redeemable bearer. [Worker transport](../../apps/server/src/workers.rs) · [Worker registry](../../packages/storage/src/workers.rs) · [Authentication ADR](../adr/0003-protocol-transport-and-auth.md) |
| Local storage | `operator save` calls `CredentialStore::save_client` for the canonical origin. It prefers Keychain or the OS keyring, and can use a protected file where the keyring is known unavailable. On macOS, `-25308` during Add after a missing-item lookup permits fallback. Open, Find, and Update failures remain errors. An uncertain write is not safely equivalent to an unavailable keyring. | Reuse the origin key, storage writer, owner-only file checks and diagnostics. Serialize local changes for the origin and require a confirmed empty destination for first enrollment. Verify the credential selected from storage before activation. [CLI](../../apps/azami/src/main.rs) · [Credential store](../../packages/config/src/credentials.rs) · [Configuration](../configuration.md) |
| Interactive boundary | Explicit input on commands that accept it, then `AZAMI_TOKEN`, take precedence. The saved Operator store is selected only with terminal stdin. A Member seat does not imply Operator authority. `operator forget` removes local copies without revoking the server credential. | Require an interactive terminal for enrollment and approval, and preserve credential selection for existing commands and automation. Report an environment override before enrollment. TTY is a CLI interaction guard. Server-side authentication and explicit approval enforce authority. Provide separate server-side revocation. [CLI conventions](../conventions/cli.md) · [Saved credentials contract](../../openspec/changes/archive/2026-12-21-save-operator-credential/specs/operator-credential/spec.md) |

## Approval options

| Option | Advantages | Dependencies and limits |
| --- | --- | --- |
| Authenticated Operator terminal, recommended first | Works over SSH, in a private tailnet, and on ordinary HTTPS without a browser identity provider. Reuses an Operator's existing credential and keeps prompts in the CLI. | Requires an already authenticated terminal. No-code bootstrap still uses the administrator procedure above. |
| Server approval page | Works naturally from a phone or browser already signed in to the deployment. | Requires a trusted browser identity provider or Azami sign-in, explicit mapping to the deployment Operator, secure sessions and CSRF protection, plus the same review and confirmation. A public page or access to the tailnet does not confer approval authority. |
| Deployment-admin approval, e.g. tailnet identity or external IdP | Can eventually reuse a deployment's established interactive identity. | Deployment-specific integration. Validate trusted proxy provenance and map an explicit identity or group to Operator; treat this as an opt-in browser authentication adapter. Avoid building it into the OSS core flow. |

GitHub CLI demonstrates the interactive and durable-storage user experience.
Azami can use the split-channel pattern without introducing an external OAuth
provider or claiming device-grant interoperability. RFC 8628 separates a
human code from the high-entropy secret used by the requesting device,
recommends finite expiry and polling backoff, and describes device
disambiguation and remote phishing. [RFC 8628, sections 3 and 5](https://www.rfc-editor.org/rfc/rfc8628.html#section-3)
· [GitHub CLI login](https://cli.github.com/manual/gh_auth_login)

## Design references

The [enrollment design](../../openspec/changes/archive/2026-12-28-trust-private-network-certificates/design.md)
owns budgets, deadlines and the completion transaction. Use the
[deployment procedure](../operations/server.md#enrollment-after-server-replacement-or-restore)
for replacement or recovery. The
[code registration decision](../../openspec/changes/archive/2026-12-28-trust-private-network-certificates/design.md#use-code-registration-on-matching-builds)
describes enrollment with matching builds.

Verification and approval remain separate. Public HTTPS, tailnet HTTPS,
and provisioned private CA can use the same verified-origin flow. A
future browser integration would need a trusted identity source and an
explicit Operator mapping. [Azami remote access](../operations/server.md#remote-access)
· [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve)
