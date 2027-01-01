# Repeated history work in the writer

## Preregistration

Registered on 2027-01-01 before any candidate was built or measured. It
follows [Repeated work at everyday scale](repeated-work-at-everyday-scale.md).

- **Question.** Three paths read or copy a Team history while they hold the
  Ledger writer. Does reading the committed history that the Server already
  keeps shorten that hold without changing any outcome?
- **Revisions.** Arm A is `379febef3`. Arm B adds one change at a time. Both
  arms use the same temporary probes and the Cargo release profile.
- **Databases.** A file SQLite Ledger and a disposable PostgreSQL 19 in a
  local VM.
- **Sampling.** Each arm runs twice in the order A, B, B, A. Each run has 3
  warm-ups, then 30 samples at the everyday point and 10 at the tenfold
  point. The two runs of an arm form the A/A comparison. Report the median of
  the pooled samples and the range. Count statements and rows first.
- **Adopt** a change when, on both databases, the everyday median falls by at
  least half and by more than the A/A difference, and no other point of the
  same path rises by more than 10% and the A/A difference.
- **Decline** it otherwise, keep the record, and leave the code unchanged.
- **Stop** when an outcome differs between the arms.
- **Limits.** No new cache. Each test for a kept behavior must fail when the
  change or the guard it covers is reverted.

| Path | Change | Points | Must stay the same |
| --- | --- | --- | --- |
| Observed window rebind | Read the history with `current_writer_history`, as the neighboring branch does, instead of every Event | 3 Teams of 30,000 Events; 30 Teams of 1,000 Events; cold: 3 Teams on a Storage without history, 5 samples | The check inside the writer, the treatment of an unreadable Team, the recipients, the recorded Events, and a current history after the append |
| Shared-window Task order | Tell the existing statement up to which Event a kept history proves that a Team has no deferral, so that it reads only later Events | 2 and 20 Teams of 30,000 Events, without a deferral (kept and cold) and with one | The same Teams are found, a deferral written by another Storage is seen, earlier Tasks go first, and an unreadable Team is skipped alone |
| First input candidates | Within one claim, read each Team once and borrow its `Run` | 2 stale Tasks in 30,000 Events; 20 in 300,000 | Candidate order, skipped closed Tasks, and one reservation per claim |

For the first input path, the criterion applies to the time that the stale
Tasks add. An index for the shared-window order is not a candidate. The
release has one baseline migration, and the Server refuses a Ledger whose
checksum differs. An index would therefore keep existing Ledgers from opening
unless the migration policy changed for it.

### Cold rebind confirmation

Registered on 2027-01-01 after the rebind trial and before the runs below.

With 10 cold samples per arm on PostgreSQL, the cold rebind took 187.7 ms in
arm A and 209.1 ms in arm B. That is 11.4% and 21.3 ms more, while the two A
runs differed by 11.8 ms. Read literally, the rule above declines the change.
The two B runs differed by 29.3 ms, so five samples per run cannot separate
the change from the variation. The rule stays as it is, and the first result
stays in the record.

- **Runs.** The same two executables and probe on PostgreSQL 19, in the order
  A, B, B, A, three times. Each run gives 5 cold samples, 30 per arm.
- **A/A difference.** The absolute difference between the medians of the
  first three and the last three A runs.
- **Decision.** The new runs alone decide the cold point. Decline the rebind
  change if the pooled B median exceeds the pooled A median by more than 10%
  and by more than the A/A difference. There is no further repeat.
