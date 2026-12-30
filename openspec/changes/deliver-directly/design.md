# Direct delivery

The Ledger owns the recorded intent, conditional claim, committed input
permission, and outcome. For a Message, the claim checks the current recipient.
For a Team closure notice, it checks the recipient captured at closure. The
Worker uses the authorized destination and reports evidence about that attempt.
Queue acceptance and an uncertain outcome prevent another submission; a
matching late Receipt can settle the original attempt.

After definitive non-submission, the Server uses the existing heartbeat and
ordinary claim until an ordinary Message's current delivery deadline. Team
closure notices use heartbeat retry for five minutes from the first refusal,
then re-evaluate only when the connection or observation changes within the
existing delivery lifetime. Do not add another Worker retry or reset a deadline.

Use native input when the recipient has a native route. An unavailable or failed
native route does not authorize host input. For an established conversation with
no native route, the plugin may use guarded input through the official host API
only when it can enforce the expected conversation at submission. A window with
no conversation can receive its first whole item through the official host API
under the existing first-input authorization. All host-specific behavior stays
in the plugin.

The shared delivery path owns input evidence and recovery. The Message command
owns sender and recipient authority, body retention, and inbox reads. Task
cancellation owns the state transition, the identity of the assignee notified,
and cancellation-specific guidance. The delivery path handles the committed
notification from either command.

Message display uses existing delivery evidence and authorized history. The write response reads current Worker observations without waiting for a new report. Read and delivery presentation derive the eight-digit reference from the recorded sender Team ID. The history marker uses the same pending predicate as the command hint. The CLI commands, JSON contract, persisted schema, and response wait stay the same.
