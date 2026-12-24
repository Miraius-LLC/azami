# PostgreSQL rollback with a restored window

On December 24, 2026, an isolated PostgreSQL 19 fixture used Server and
CLI builds `b80655942` and `f92e48aeb`. The same Ledger was opened by
the base, the candidate, and then the base again, with the previous
Server stopped before each start. The fixture used a synthetic enrolled
Worker and two seats. One pending Message, a Message with uncertain
input, and an open Task predated the candidate.

The candidate observed a replacement window for the same placement and
stored one input-outcome-unknown notice. It also created a Task and
stored a Result. On restoring the base, readiness returned HTTP 200.
The base CLI read the current seat, the waiting Message, the unknown
outcome, both Tasks and the candidate Result. It wrote another Message
against the restored window. The waiting rows still contained the
unknown-outcome notice. Both builds shut down with exit 0. The focused
fixture passed once with exit 0.

The rehearsal covers this pair, its synthetic observations, and the
stored states above. Live provider input, simultaneous Server
generations, and rollback after newer schema changes were outside the
test. The first attempt exited 1 before the test ran. Three fixture
iterations exited 101 before the successful run. They stopped at the
Worker handshake, the first base CLI write, and a rollback Task-read
assertion, respectively.

| Restricted evidence | SHA-256 |
| --- | --- |
| Final log | `7ab49e7b62fde06d51f84625a8b60146fcecc549980ed84c561132eb6287ad6d` |
| First attempt | `a31f470a402805f465c48f169286a3f9f1dbaae71c32d26ae5ad6120c8b91329` |
| Fixture source | `05774b78ce4818371d0694a756644bea47ac1da66d6822389f0bd4ab2922e763` |
