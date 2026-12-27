# Use Azami with Herdr

[Install and register Azami](../../docs/getting-started.md#start-with-the-cli)
first. Have Herdr 0.9.5 or later, an authenticated Codex CLI, and `jq` on
your PATH. For a new Codex integration, run `herdr integration install codex`.
Run `herdr` in its own terminal and leave it open. For the local SQLite trial,
use its environment and set `HERDR_SESSION=azami-preview` in the Herdr and
plugin setup terminals. Enable the integration by selecting the Herdr plugin
in `azami setup` or by running `azami plugin install herdr`.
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

Follow any Codex hook trust prompts. If Picker shows **Waiting for
conversation**, send the first message in that window, such as “Reply ready”.
Leave Picker open. It refreshes the row as the Worker verifies the
conversation and keeps your existing selections.

<a id="start-a-formation-run"></a>

### Create a Team

From any pane in the working directory, open the
[Herdr picker](../../docs/architecture/agent-and-shell-integration.md#create-a-team-from-picker).
Use `formation.toml` and name the Team `first-review`. Focus the `lead`
window and press C to select the coordinator. Press L to switch to
**Other locations on this machine** and find the reviewer. Focus the
reviewer and press Space, then review and confirm. The shell can open
Picker. The selected agent window takes the coordinator seat and receives
the seating notice. Picker shows the Team name and gives the delivery
check command for a queued or unconfirmed notice.

Azami sends a short seating notice only when Herdr shows a fresh Codex prompt
with its empty-input placeholder. If the notice is skipped, send your first
message in that window to attach it to the seat. The
[Worker log](../../docs/operations/server.md#read-worker-logs) records why the notice
waited. Tasks and Messages then use native delivery.
Typing after the screen check or a paste that is still in progress can be
submitted with the notice.

To create the same Team from the CLI, ask the agent in the `lead` pane to
run the following command there. The saved Worker enrollment supplies
the server address and the authority for this first Team.

```sh
azami team create first-review --formation formation.toml \
  --seat 'lead=lead@lead' --seat 'reviewer=reviewer@reviewer' \
  --command-id first-review-team
```

If Azami cannot verify a pane, check both agent turns and the Worker connection
before retrying the CLI command with the same Command ID.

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
groups visible Teams by the coordinator's machine. Settings shows the local
machine name, whether the Worker is running and starts at login, the Worker
build, and agent Hook and skill status.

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
`lead` with the command to close the Task. If you need to reread the Result,
use `azami task read TASK_ID --team first-review`.
