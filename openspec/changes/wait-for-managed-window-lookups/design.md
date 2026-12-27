## Decision

Use one bounded admission point for managed target resolution. Admit each request against its existing local observation deadline and correlate it with the current delivery child. Keep the seat continuation and reconnect channel independent. Return the existing CLI timeout result when the local observation expires.
