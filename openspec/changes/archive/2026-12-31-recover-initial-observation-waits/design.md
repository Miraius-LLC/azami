# Design

Keep known waiting registration positions on the subscription. A matching
observation wakes those positions directly, preserving progress in the
ordinary and capacity scans. A replacement subscription can rebuild the
positions from the existing reoffer scan. This keeps an initial retry from
walking the intervening settled history and requires no new Ledger state.

Keep a position when earlier work holds the window, and wake it when that
work advances. If the blocker is a known cancellation, send it through
the existing reservation path and wait for publication. An unanswered
read-only check yields to the rest of the current batch and the ordinary
scan. The usual retry and observation signals can revisit it.

Discovery confers no input authority. A changed observation invalidates
the affected work, while generation, seat and ordering checks still gate
every reservation and offer.
