# Enrolled Team creation occupancy reads

## Preregistration

Compare the full-history occupancy read at `7ed20fe4` with the candidate's
active Team and pane filter. Use an identical fixture on SQLite and local
disposable PostgreSQL. Start with four live Teams, of which two held one of
the candidate pane pairs. Add 32 closed Teams whose old seat matched a third
candidate. Count history statements, Teams and event rows delivered for
replay. Adopt if no closed or unrelated Team is returned, live occupancy
agrees with the fixture, and each nonempty check still uses one statement.

Run each database and population once with the same rows for both queries.
The baseline fixture calls the previous history query and replays its
results. The candidate uses its actual query. The separate CLI fixture
counts application SQL statements and successful transaction boundaries for
the first unseated Team creation. It excludes fixture setup, pool
housekeeping and transport protocol overhead. Compare the before and after
occupancy statement counts to account for the full command's SQL change.
These deterministic checks do not estimate wall-clock variation or physical
network round trips. A failed fixture is recorded and diagnosed before
counting results.
