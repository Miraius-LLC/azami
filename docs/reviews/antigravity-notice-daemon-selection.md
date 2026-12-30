# Shared CLI daemon selection for startup notices

Azami verifies the receiver and the daemon's live loopback connection
before reserving a notice. The hidden sender receives a conversation
identifier, a short notice, and the receiver's working directory.
The provider resolves the local server when the sender attaches.
Azami does not pass the verified endpoint to the provider.

The [Antigravity CLI reference](https://antigravity.google/docs/cli/reference/)
documents `--server` as attaching to a running shared server and
failing if none is available. The
[Agent View guide](https://antigravity.google/docs/cli/agent-view/#shared-local-cli-server)
describes one discovery file per CLI data directory and the Remote
Control daemon that can also serve that role. The reference does not
document an option to supply a particular local daemon endpoint (checked
December 31, 2026).

The isolation fixture connects to one of two loopback listeners as the
receiver. It then invokes Azami's actual PTY child and gives a substitute
provider a separate discovery value. It checks a matching discovery
value, a discovery value pointing to the second listener while both
are available, and the first listener disappearing before the child
starts. The fixture can establish whether Azami conveys the verified
endpoint to the sender. It cannot establish that a particular Antigravity
version will choose another daemon in that window.

The sender carries only the notice. The hook must separately match the
receiver, daemon, conversation, and original notice before it can return
the body. Test both the disappearance and replacement cases again if
the public CLI gains an explicit endpoint option. The output should fail
closed if the chosen daemon has disappeared, with no notice sent to the
replacement and no body replay.

## Isolation result

The fixture ran the startup notice child from the clean integrated
build at 18b333017. The child arguments and daemon selection were
unchanged through b18f1e3c0. No Antigravity binary or account was used.

| Verified receiver | Discovery when the child starts | Notice observed |
| --- | --- | --- |
| First listener is still connected | First listener | First listener only |
| First listener is still connected | Second listener | Second listener only |
| First listener has closed | Second listener | Second listener only |

The last two cases fail the fixture's expected endpoint match. The
provider in the fixture follows its synthetic discovery file, so these
results establish the missing constraint in Azami's child invocation.
They do not establish that the installed provider accepts multiple
simultaneous daemons, resumes into another daemon after replacement,
or exposes any body there. Keep endpoint pinning pending a supported
provider interface or a separately approved transport design.

## Public status preflight

The provider's documented `agy server status` command reports the
current discovery result, including the PID and loopback address.
Before launching the sender, Azami calls this command with the same
executable and working directory and inside the original delivery
deadline. It requires a successful running status, exactly one PID and
address matching the receiver's verified daemon, and a live daemon
generation. An absent, incomplete, or different result leaves the
Message waiting.

The status command and attachment are separate operations. Discovery
can still change during attachment. The hook continues to enforce the
verified daemon generation and original conversation before exposing
the body. The post-status substitution test covers that boundary.
