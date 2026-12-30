## Context

The Server already treats a terminal target without a window identity as an incomplete layout. A timed-out refresh can use this representation while withholding window, session, foreground, and input evidence.

## Goals / Non-Goals

Preserve the existing hold for verified conversations and the existing input checks. Keep the wire protocol, Ledger, and timeout budgets.

## Decisions

Keep the prior target address in the local view and clear its window and conversation evidence. A complete refresh replaces these rows and allows ordinary window-loss reconciliation. The Server already understands both reports.

Waiting for an additional report in the notice writer alone would leave other consumers with a misleading complete layout and would also delay confirmed closes. An explicit wire field could express completeness directly, but would require both endpoint builds to understand it. The existing incomplete-layout representation preserves compatibility.

## Risks / Trade-offs

Until a successful refresh arrives, the layout cannot establish absence for other adapter windows on the same Node. Positive native closure evidence and the limited continuity proof for verified conversations keep their existing handling.
