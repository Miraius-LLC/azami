# Use Azami with Herdr

[Install and register Azami](../../docs/getting-started.md#start-with-the-cli)
first. Have Herdr 0.9.5 or later, an authenticated Codex CLI, and `jq` on
your PATH. For a new Codex integration, run `herdr integration install codex`.
Run `herdr` in its own terminal and leave it open. For the local SQLite trial,
use its environment and set `HERDR_SESSION=azami-preview` in the Herdr and
plugin setup terminals. Enable the integration by selecting the Herdr plugin
in `azami setup` or by running `azami plugin install herdr`.
After upgrading, run `azami plugin install herdr` to refresh the bundled
plugin files. Picker uses the `azami` executable on Herdr's PATH.
For Herdr's own plugin commands, use its registered ID `azami`, for example
`herdr plugin list --plugin azami`.

If you are following the local SQLite trial, launch the foreground Worker
from the trial directory with Herdr's socket. Stop any foreground Worker
you started for that trial first.

```sh
herdr_socket=$(herdr status server --json | jq -er 'select(.running) | .socket') &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker start
```

## Seat the panes

Use one working directory for the Formation file and both Herdr workspaces.
For the local trial, use the same `azami-preview` directory. For an HTTPS
server, use a fresh directory for the walkthrough. In that directory, write
the two-Role Formation and open two Codex panes:

```sh
cat > formation.toml <<'TOML'
version = 1
id = "two-seat-review"
coordinator = "lead"

[[roles]]
id = "lead"

[[roles]]
id = "reviewer"
TOML

for member in lead reviewer; do
  pane=$(herdr workspace create --cwd "$PWD" --label "$member" --no-focus |
    jq -er '.result.root_pane.pane_id') &&
  herdr pane rename "$pane" "$member" &&
  herdr agent start "$member" --kind codex --pane "$pane" || break
done
```

Follow any Codex hook trust prompts. Choose a coordinator with a verified
conversation. An eligible Codex Member window can be selected before its
conversation starts. Picker keeps your choices while it refreshes.

<a id="start-a-formation-run"></a>

### Create a Team

From an agent window or shell in the working directory, open the
[Herdr picker](../../docs/architecture/agent-and-shell-integration.md#create-a-team-from-picker).
Use `formation.toml` and name the Team `first-review`. Focus the `lead`
window after the list finishes loading and press C to select the coordinator.
Press L to switch to
**Other locations on this machine** and find the reviewer. Focus the
reviewer and press Space, then review and confirm. The selected agent window
takes the coordinator seat and receives
the seating notice. Picker shows the Team name and gives the delivery
check command for a queued or unconfirmed notice.

Creation and Member addition send a seating notice only to the coordinator.
The Member windows receive no input from seating. For an eligible Codex
window without a conversation on macOS or Linux, Azami uses Herdr to deliver
one first Task or Message with its full body when Herdr reports the window
visibly idle. If the window is waiting for your confirmation, delivery waits
for you to respond. A confirmation can still appear between Herdr's readiness
check and submission. Azami attaches the first verified conversation to the
same seat and sends later work directly to it.

With stock `codex --no-daemon`, a later delivery can take close to ten seconds
even when the conversation is idle. During an active turn, it can wait until
the turn ends.

To create the same Team from the CLI, ask the agent in the `lead` pane to
run the following command there. The saved Worker enrollment supplies
the server address and the authority for this first Team.

```sh
azami team create first-review --formation formation.toml \
  --seat 'lead=lead@lead' --seat 'reviewer=reviewer@reviewer' \
  --command-id first-review-team
```

If Azami reports an unknown result, follow the suggested `azami team show`
or `azami team list` read to inspect the Team. If the Team is absent, check
the Worker and verify the selected windows before starting another creation.

### Change the seats or disband

From the coordinator's pane, press Space to mark seat changes. Press Tab
to reach Confirm, then Enter to review and apply the changes. Seats with
unfinished Tasks show the blocker. If a seat changes before confirmation,
press R to refresh and select the affected row again. Other pending marks
stay selected.

The Seat column shows names such as `lead` and `reviewer`. Role shows
Coordinator, Member, or Unselected. Narrow windows omit the Seat column.

Choose Disband Team in the action frame and review the closure. If confirmation
loses its reply, press Enter to check the outcome in Picker.

### Find Teams and check Worker settings

Use Left or Right while the window list has focus to switch views. Teams
groups visible Teams by the coordinator's machine. From a Team you coordinate,
you can add an eligible Codex window even before its conversation starts.
Settings shows the local machine, Worker state and build, and agent Hook and
skill status.

If Picker cannot find a window, compare the socket reported by
`azami node show` with `herdr status server --json` in the intended Herdr
session. A new managed Worker uses an absolute `socket` under
`[plugins.herdr.worker]`, then `provider_socket` under `[worker]` in the
deployment file, then the discovered default. To change a saved socket, set
`[plugins.herdr.worker].socket` in trusted user configuration, start Herdr
at the new address, run `azami worker restart`, and verify with
`azami node show`.

## Send one Task and read the Result

Ask `lead` to send a Task to `reviewer` and keep the returned `result.task_id`.

```sh
azami --json task create --team first-review reviewer \
  --summary 'Calculate 2 + 2 and report how you checked it. Leave files unchanged.' \
  --acceptance 'The Result gives the sum and confirms no files changed.' \
  --command-id first-review-task
```

A successful create records the Task. For delivery status, check
`result.delivery` and run the `team show` command in `result.next_commands`.

In `reviewer`, read the delivered Task, which includes its scope and
acceptance criteria. If Delivery is still pending, the verified seat can read
the existing Task with `azami task list --team first-review --json`.

<a id="create-write-read-and-close-a-task"></a>

In `reviewer`, send the Result on standard input using the delivered
`azami task write` command. On an eligible route the Result arrives in
`lead`. From that seat, confirm the recorded Result with
`azami task read TASK_ID --team first-review`, then accept it with
`azami task close TASK_ID --team first-review`. Use the Task ID returned by
the create command in both commands. When the Team's work is complete, run
`azami team close first-review` from `lead`.
