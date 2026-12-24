## Context

A command can commit after its response is lost. A refusal of the next
attempt does not settle the earlier attempt.

## Goals / Non-Goals

Reuse Command IDs for routine Ledger writes. Preserve existing identity,
deadline, authority, and input checks. Keep enrollment, local credential
changes, and execution of external input outside this change.

## Decisions

- Retry add-only Member seating on the same authenticated connection
  configuration with the same prepared request. The manual form retains the
  ordered role/label inputs and immutable Team ID. Historical intent is
  checked before resolving labels.
- For prepared Task creation, completion, and reports, preserve the
  Team, actor placement, canonical targets, and wire input. Reuse the
  existing lookup where available. If unresolved, make one write attempt
  with a fresh proof. Report retry commands require the original stdin.
- Message submission already reconciles by its server-issued ID and can
  resubmit while its preparation is pending. Once sealed as unrecorded, this
  preparation cannot submit again. Use the existing lookup and unrecorded
  guidance.
- A Message preparation can allocate an ID before the last local seat
  check. The CLI returns that check's original error before Execute.
  An unavailable observation or verification timeout allows another
  invocation after the seat can be checked again.
- Keep `retry_safe` as the existing retry classification. When the original
  write remains uncertain, the optional `retry_same_command` names the
  permitted exact repeat. Keep the existing JSON `next_commands` as
  inspection guidance. A new ID still starts a new write.

| Write | Recovery |
| --- | --- |
| `member add ROLE@LABEL`, `member add --new-role` | Exact add-only request, with fixed resolved seats and revision. |
| Prepared `task create`, `task close`, `task cancel`, and `task write` (Progress and Result) | Existing recorded lookup where available, followed by at most one prepared replay. |
| `message write`, including broadcasts | Current server-issued ID protocol. A sealed preparation can only be queried. |
| `team create` | Existing start replay and picker recovery. |
| `team rename`, `team close`, Operator `task cancel`, and legacy Task RPCs | Existing guidance. A closed Team can no longer prepare Member writes. Named targets and legacy routes keep their current resolution and admission contracts. |
| Member move, delete, rebind, reconnect, restart, and other seating plans | Existing lookup or inspection. These can depend on separately confirmed pane intent or request a new process. |
| Delivery input, local services and credentials, pairing, enrollment, and revocation | Existing guidance. These can involve effects outside the Command ID record or one-use inputs. |

## Risks / Trade-offs

A changed seat or unavailable proof can prevent recovery after Execute.
The CLI keeps the outcome unknown in that case. stdin is never copied
into diagnostics.
