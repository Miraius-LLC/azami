# Design

## Context

The Server already retains a deadline for each start-unconfirmed notice.
Owned Worker retries reconcile an uncertain submission by checking the
conversation for the original notice.

## Decisions

- Send the stored deadline in the existing offer body deadline field.
- Bound the owned Worker check by both that deadline and its normal
  delivery budget. Finish the local attempt when the budget has elapsed.
- Keep checks read-only after an uncertain outcome and report through the
  existing delivery result path.

## Verification

The Server fixture confirms that the offer carries the retention deadline.
The Worker test `owned_start_notice_stops_read_only_retries_at_expiry`
checks a retry before and at expiry.
